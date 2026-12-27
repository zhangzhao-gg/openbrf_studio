/*
 * [INPUT]: 标准输入中的 MCP 请求，每行一条 JSON-RPC
 * [OUTPUT]: 限于指定目录的资源查询、批量执行与写入结果
 * [POS]: 供 Agent 连续调用的常驻入口，MOD 只在变化后重新读取
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::Action;
use crate::{Args, SKILL};
use anyhow::{Context, Result, bail, ensure};
use clap::{CommandFactory, FromArgMatches};
use openbrf_studio::{Catalog, transfer::Request};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    path::{Component, Path, PathBuf, Prefix},
};

/// 无握手的版本，每个请求自带协议版本。
const STATELESS: &str = "2026-07-28";
/// 以 initialize 开始会话的版本，由新到旧。
const SESSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

// 本体在启动时固定。常用的来源和目标 MOD 同时驻留，切换项目时释放旧索引。
const MAX_CATALOGS: usize = 4;

struct Server {
    /// 允许读写的目录，启动后不再变化。
    roots: Vec<PathBuf>,
    module: Option<PathBuf>,
    game: Option<PathBuf>,
    open: Vec<Catalog>,
    syntax: clap::Command,
    /// 正在执行一批只读命令。
    sharing: bool,
    /// 这批命令已经检测过文件变化。
    settled: bool,
}

struct Failure {
    code: i32,
    message: String,
    data: Value,
}

impl Failure {
    fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: Value::Null,
        }
    }
}

fn identity() -> Value {
    json!({"name": "openbrf-studio", "version": env!("CARGO_PKG_VERSION")})
}

fn tools() -> Value {
    let schema = json!({
        "type": "object",
        "properties": {
            "args": {
                "type": "array",
                "items": {"type": "string"},
                "minItems": 1,
                "description": "openbrf-studio 的子命令和参数，例如 [\"troop\", \"42\"] 或 [\"uses\", \"texture\", \"cloth.dds\"]。[\"help\"] 列出全部子命令。"
            },
            "batch": {
                "type": "array",
                "items": {"type": "array", "items": {"type": "string"}, "minItems": 1},
                "minItems": 1,
                "description": "一次执行多条命令，代替 args。每项与 args 相同，按顺序返回结果数组，失败的一项为 {\"error\"}，不影响其余项。"
            },
            "module": {
                "type": "string",
                "description": "含 module.ini 的 MOD 目录。须在启动时允许的目录内，省略时使用启动参数 --module。"
            }
        }
    });
    json!([
        {
            "name": "query",
            "title": "查询战团资源",
            "description": "只读查询：scan、list、inspect、trace、troop、item、uses、check、texture、geometry，以及不带 --apply 的 edit 和 transfer 计划。返回 JSON。",
            "inputSchema": schema,
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "write",
            "title": "写入文件",
            "description": "会产生文件的命令：带 --apply 令牌的 edit 和 transfer，以及用 --out 导出文件的 render、texture 和 smd。写入 MOD 前先用 query 取得计划，由用户确认后再携带计划中的 token。",
            "inputSchema": schema,
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}
        }
    ])
}

impl Server {
    /// 路径由调用方传入，只接受启动时允许的目录。网络和设备路径在访问文件系统之前拒绝。
    fn allowed(&self, path: &Path) -> Result<PathBuf> {
        self.resolve(path, None)
    }

    fn resolve(&self, path: &Path, extra: Option<&Path>) -> Result<PathBuf> {
        let network = matches!(path.components().next(), Some(Component::Prefix(p))
            if !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
        let named = self.roots.iter().any(|root| path.starts_with(root));
        ensure!(!network || named, "不接受网络或设备路径");
        ensure!(path.is_absolute(), "需要绝对路径 {}", path.display());
        let real = path
            .canonicalize()
            .with_context(|| format!("找不到 {}", path.display()))?;
        ensure!(
            extra == Some(real.as_path()) || self.roots.iter().any(|root| real.starts_with(root)),
            "{} 不在允许的目录内，请在启动 serve 时用 --allow 指定",
            path.display()
        );
        Ok(real)
    }

    fn catalog(&mut self, module: Option<&PathBuf>) -> Result<&Catalog> {
        let module = module
            .or(self.module.as_ref())
            .context("需要 module 参数或启动时的 --module 目录")?;
        let active = self.open.iter().position(|c| c.directories().0 == module);
        let open = || Catalog::open_explicit(module, self.game.as_deref());
        match active {
            Some(index) => {
                if !self.settled && self.open[index].changed() {
                    self.open[index] = open()?;
                }
                self.open[..=index].rotate_right(1);
            }
            None => {
                self.open.insert(0, open()?);
                self.open.truncate(MAX_CATALOGS);
            }
        }
        // 同一批只读命令固定使用同一个 MOD。
        self.settled = self.sharing;
        Ok(&self.open[0])
    }

    /// 命令自身携带的路径也必须在允许的目录内。
    fn confine(&self, action: &Action) -> Result<()> {
        match action {
            Action::Transfer { request, .. } => {
                // 与执行时使用同一个类型，写法不同的请求不会漏检
                let request: Request = serde_json::from_str(request)?;
                let paths = [&request.source, &request.file];
                if let Some(game) = &request.source_game {
                    self.resolve(game, self.game.as_deref())?;
                }
                for path in paths.into_iter().flatten() {
                    self.allowed(path)?;
                }
            }
            Action::Import(import) => {
                for path in import.reads() {
                    self.allowed(path)?;
                }
            }
            Action::Merge(merge) => {
                self.allowed(&merge.from)?;
            }
            Action::Pack(pack) => self.creatable(&pack.out)?,
            Action::Clone(clone) => self.creatable(&clone.out)?,
            Action::Texture { out, .. } => {
                if let Some(out) = out {
                    self.creatable(out)?;
                }
            }
            Action::Smd(smd) => self.creatable(&smd.out)?,
            #[cfg(feature = "render")]
            Action::Render(render) => self.creatable(&render.out)?,
            Action::Update(_)
            | Action::View { .. }
            | Action::Inspect(_)
            | Action::Edit(_)
            | Action::Serve { .. }
            | Action::Scan
            | Action::Trace { .. }
            | Action::List { .. }
            | Action::Troop { .. }
            | Action::Item { .. }
            | Action::Uses { .. }
            | Action::Check { .. }
            | Action::Geometry { .. } => {}
        }
        Ok(())
    }

    fn creatable(&self, file: &Path) -> Result<()> {
        ensure!(file.file_name().is_some(), "输出路径缺少文件名");
        self.allowed(file.parent().context("输出路径缺少目录")?)?;
        Ok(())
    }

    fn run(&mut self, tool: &str, arguments: &Value) -> Result<Value> {
        let module = arguments["module"]
            .as_str()
            .map(|path| self.allowed(Path::new(path)))
            .transpose()?;
        let list = &arguments["batch"];
        if list.is_null() {
            return self.command(tool, &arguments["args"], module.as_ref());
        }
        ensure!(arguments["args"].is_null(), "args 与 batch 只能传一个");
        let list = list.as_array().context("batch 需要数组")?;
        self.sharing = tool == "query";
        let results = list
            .iter()
            .map(|args| {
                self.command(tool, args, module.as_ref())
                    .unwrap_or_else(|e| json!({"error": format!("{e:#}")}))
            })
            .collect();
        (self.sharing, self.settled) = (false, false);
        Ok(Value::Array(results))
    }

    fn command(&mut self, tool: &str, args: &Value, module: Option<&PathBuf>) -> Result<Value> {
        let args: Vec<String> =
            serde_json::from_value(args.clone()).context("args 需要字符串数组")?;
        let line = std::iter::once("openbrf-studio").chain(args.iter().map(String::as_str));
        let parsed = self
            .syntax
            .try_get_matches_from_mut(line)
            .and_then(|m| Args::from_arg_matches(&m));
        let parsed = match parsed {
            Ok(parsed) => parsed,
            Err(e) if !e.use_stderr() => return Ok(json!({"help": e.to_string()})),
            Err(e) => bail!("{e}"),
        };
        ensure!(parsed.game.is_none(), "本体目录在启动时用 --game 指定");
        ensure!(parsed.module.is_none(), "MOD 目录用 module 参数指定");
        let action = parsed.action.context("请指定子命令")?;
        ensure!(
            !matches!(action, Action::Update(_)),
            "请在终端单独运行更新命令"
        );
        // 用解析后的命令判断副作用，避免将查询词误认成选项。
        let writes = match &action {
            Action::Edit(edit) => edit.apply.is_some(),
            Action::Import(import) => import.apply.is_some(),
            Action::Merge(merge) => merge.apply.is_some(),
            Action::Pack(_) | Action::Clone(_) => true,
            Action::Transfer { apply, .. } => apply.is_some(),
            Action::Texture { out, .. } => out.is_some(),
            Action::Smd(_) => true,
            #[cfg(feature = "render")]
            Action::Render(_) => true,
            // 逐个列出，新增命令时必须先判断它会不会写文件
            Action::Update(_)
            | Action::View { .. }
            | Action::Inspect(_)
            | Action::Serve { .. }
            | Action::Scan
            | Action::Trace { .. }
            | Action::List { .. }
            | Action::Troop { .. }
            | Action::Item { .. }
            | Action::Uses { .. }
            | Action::Check { .. }
            | Action::Geometry { .. } => false,
        };
        ensure!(
            !writes || tool == "write",
            "query 只读，带 --apply 或 --out 的命令请用 write"
        );
        ensure!(writes || tool == "query", "write 只允许确认写入或导出文件");
        self.confine(&action)?;
        action.query(self.catalog(module)?)
    }

    fn call(&mut self, method: &str, params: &Value) -> Result<Value, Failure> {
        let requested = &params["_meta"][VERSION_KEY];
        if let Some(version) = requested.as_str()
            && version != STATELESS
        {
            let mut e = Failure::new(-32022, "不支持的协议版本");
            e.data = json!({"supported": [STATELESS], "requested": version});
            return Err(e);
        }
        let cacheable = |mut result: Value| {
            result["ttlMs"] = json!(3_600_000);
            result["cacheScope"] = json!("public");
            result
        };
        let result = match method {
            "initialize" => {
                let wanted = params["protocolVersion"].as_str().unwrap_or_default();
                let version = SESSIONS
                    .into_iter()
                    .find(|v| *v == wanted)
                    .unwrap_or(SESSIONS[0]);
                return Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": identity(),
                    "instructions": SKILL
                }));
            }
            "ping" => return Ok(json!({})),
            "server/discover" => cacheable(json!({
                "supportedVersions": [STATELESS],
                "capabilities": {"tools": {}},
                "instructions": SKILL
            })),
            "tools/list" => cacheable(json!({"tools": tools()})),
            "tools/call" => {
                let name = params["name"]
                    .as_str()
                    .ok_or_else(|| Failure::new(-32602, "缺少工具名"))?;
                if !matches!(name, "query" | "write") {
                    return Err(Failure::new(-32602, format!("没有工具 {name}")));
                }
                let (text, failed) = match self.run(name, &params["arguments"]) {
                    Ok(value) => (value.to_string(), false),
                    Err(e) => (json!({"error": format!("{e:#}")}).to_string(), true),
                };
                json!({"content": [{"type": "text", "text": text}], "isError": failed})
            }
            _ => return Err(Failure::new(-32601, format!("未知方法 {method}"))),
        };
        Ok(tag(result))
    }
}

fn tag(mut result: Value) -> Value {
    result["resultType"] = json!("complete");
    result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": identity()});
    result
}

pub fn serve(
    module: Option<PathBuf>,
    game: Option<PathBuf>,
    allow: &[PathBuf],
    input: impl BufRead,
    mut output: impl Write,
) -> Result<()> {
    let canonical = |p: PathBuf| {
        p.canonicalize()
            .with_context(|| format!("找不到 {}", p.display()))
    };
    let module = module.map(canonical).transpose()?;
    let game = game.map(canonical).transpose()?;
    let mut roots = allow
        .iter()
        .cloned()
        .map(canonical)
        .collect::<Result<Vec<_>>>()?;
    roots.extend(module.iter().cloned());
    let mut server = Server {
        roots,
        module,
        game,
        open: Vec::new(),
        syntax: Args::command(),
        sharing: false,
        settled: false,
    };
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Err(e) => Err((Value::Null, Failure::new(-32700, e.to_string()))),
            Ok(request) => {
                // 通知不需要应答
                let Some(id) = request.get("id").cloned() else {
                    continue;
                };
                match request["method"].as_str() {
                    None => Err((id, Failure::new(-32600, "缺少 method"))),
                    Some(method) => match server.call(method, &request["params"]) {
                        Ok(result) => Ok((id, result)),
                        Err(e) => Err((id, e)),
                    },
                }
            }
        };
        let message = match reply {
            Ok((id, result)) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((id, e)) => {
                let mut error = json!({"code": e.code, "message": e.message});
                if !e.data.is_null() {
                    error["data"] = e.data;
                }
                json!({"jsonrpc": "2.0", "id": id, "error": error})
            }
        };
        writeln!(output, "{message}")?;
        output.flush()?;
    }
    Ok(())
}
