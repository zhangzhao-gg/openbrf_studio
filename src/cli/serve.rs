/*
 * [INPUT]: 标准输入中的 MCP 请求，每行一条 JSON-RPC
 * [OUTPUT]: 与命令行相同的查询和写入结果
 * [POS]: 供 Agent 连续调用的常驻入口，MOD 只在变化后重新读取
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{Args, SKILL};
use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use openbrf_studio::Catalog;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, Write},
    path::PathBuf,
};

/// 无握手的版本，每个请求自带协议版本。
const STATELESS: &str = "2026-07-28";
/// 以 initialize 开始会话的版本，由新到旧。
const SESSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

type Key = (PathBuf, Option<PathBuf>);

struct Server {
    module: Option<PathBuf>,
    game: Option<PathBuf>,
    open: HashMap<Key, Catalog>,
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
            "module": {
                "type": "string",
                "description": "含 module.ini 的 MOD 目录。省略时使用启动参数 --module。"
            }
        },
        "required": ["args"]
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
    fn catalog(&mut self, module: Option<PathBuf>) -> Result<&Catalog> {
        let module = module
            .or_else(|| self.module.clone())
            .context("需要 module 参数或启动时的 --module 目录")?;
        let key = (module, self.game.clone());
        if self.open.get(&key).is_none_or(Catalog::changed) {
            let fresh = Catalog::open(&key.0, key.1.as_deref())?;
            self.open.insert(key.clone(), fresh);
        }
        Ok(&self.open[&key])
    }

    fn run(&mut self, tool: &str, arguments: &Value) -> Result<Value> {
        let args: Vec<String> =
            serde_json::from_value(arguments["args"].clone()).context("args 需要字符串数组")?;
        let writes = args.iter().any(|a| {
            ["--apply", "--out"]
                .iter()
                .any(|flag| a == flag || a.strip_prefix(flag).is_some_and(|r| r.starts_with('=')))
        });
        match tool {
            "query" => ensure!(!writes, "query 只读，带 --apply 或 --out 的命令请用 write"),
            "write" => ensure!(writes, "write 需要 --apply 或 --out，只读命令请用 query"),
            _ => bail!("没有工具 {tool}"),
        }
        let parsed = match Args::try_parse_from(
            std::iter::once("openbrf-studio").chain(args.iter().map(String::as_str)),
        ) {
            Ok(parsed) => parsed,
            Err(e) if !e.use_stderr() => return Ok(json!({"help": e.to_string()})),
            Err(e) => bail!("{e}"),
        };
        ensure!(parsed.game.is_none(), "本体目录在启动时用 --game 指定");
        let action = parsed.action.context("请指定子命令")?;
        let module = arguments["module"].as_str().map(PathBuf::from);
        action.query(self.catalog(module.or(parsed.module))?)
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
    input: impl BufRead,
    mut output: impl Write,
) -> Result<()> {
    let mut server = Server {
        module,
        game,
        open: HashMap::new(),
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
