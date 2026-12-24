/*
 * [INPUT]: 标准输入中的 MCP 请求，每行一条 JSON-RPC
 * [OUTPUT]: 与命令行相同的查询和写入结果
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
    collections::HashMap,
    io::{BufRead, Write},
    path::{Component, Path, PathBuf, Prefix},
};

/// 无握手的版本，每个请求自带协议版本。
const STATELESS: &str = "2026-07-28";
/// 以 initialize 开始会话的版本，由新到旧。
const SESSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

type Key = (PathBuf, Option<PathBuf>);

struct Server {
    /// 允许读写的目录，启动后不再变化。
    roots: Vec<PathBuf>,
    module: Option<PathBuf>,
    game: Option<PathBuf>,
    open: HashMap<Key, Catalog>,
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
            "description": "会产生文件的命令：带 --apply 令牌的 edit 和 transfer，以及用 --out 导出 PNG 的 render 和 texture。写入 MOD 前先用 query 取得计划，由用户确认后再携带计划中的 token。",
            "inputSchema": schema,
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}
        }
    ])
}

impl Server {
    /// 路径由调用方传入，只接受启动时允许的目录。网络和设备路径在访问文件系统之前拒绝。
    fn allowed(&self, path: &Path) -> Result<PathBuf> {
        let network = matches!(path.components().next(), Some(Component::Prefix(p))
            if !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
        let named = self.roots.iter().any(|root| path.starts_with(root));
        ensure!(!network || named, "不接受网络或设备路径");
        ensure!(path.is_absolute(), "需要绝对路径 {}", path.display());
        let real = path
            .canonicalize()
            .with_context(|| format!("找不到 {}", path.display()))?;
        ensure!(
            self.roots.iter().any(|root| real.starts_with(root)),
            "{} 不在允许的目录内，请在启动 serve 时用 --allow 指定",
            path.display()
        );
        Ok(real)
    }

    fn catalog(&mut self, module: Option<&PathBuf>) -> Result<&Catalog> {
        let module = module
            .or(self.module.as_ref())
            .context("需要 module 参数或启动时的 --module 目录")?;
        let key = (module.clone(), self.game.clone());
        let settled = self.settled;
        if self.open.get(&key).is_none_or(|c| !settled && c.changed()) {
            let fresh = Catalog::open(&key.0, key.1.as_deref())?;
            self.open.insert(key.clone(), fresh);
        }
        // 只读的一批命令共用这次变化检测
        self.settled = self.sharing;
        Ok(&self.open[&key])
    }

    /// 命令自身携带的路径也必须在允许的目录内。
    fn confine(&self, action: &Action) -> Result<()> {
        match action {
            Action::Transfer { request, .. } => {
                // 与执行时使用同一个类型，写法不同的请求不会漏检
                let request: Request = serde_json::from_str(request)?;
                let paths = [&request.source, &request.source_game, &request.file];
                for path in paths.into_iter().flatten() {
                    self.allowed(path)?;
                }
            }
            Action::Texture { out: Some(out), .. } => self.creatable(out)?,
            #[cfg(feature = "render")]
            Action::Render(render) => self.creatable(&render.out)?,
            _ => {}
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
        let writes = args.iter().any(|a| {
            ["--apply", "--out"]
                .iter()
                .any(|flag| a == flag || a.strip_prefix(flag).is_some_and(|r| r.starts_with('=')))
        });
        match tool {
            "query" => ensure!(!writes, "query 只读，带 --apply 或 --out 的命令请用 write"),
            _ => ensure!(writes, "write 需要 --apply 或 --out，只读命令请用 query"),
        }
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
    let roots = module
        .iter()
        .chain(&game)
        .chain(allow)
        .map(|p| {
            p.canonicalize()
                .with_context(|| format!("找不到 {}", p.display()))
        })
        .collect::<Result<_>>()?;
    let mut server = Server {
        roots,
        module,
        game,
        open: HashMap::new(),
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
