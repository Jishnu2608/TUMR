//! The MCP server on stdin and stdout with the rights of the person who owns this PC, as `tumr run`
//! has them: for live checks of the tools without an agent's token and its approvals. Never installed.

use std::io::{BufRead, Write};

use serde_json::Value;
use tumr_core::launcher::CoreTarget;
use tumr_mcp::{Core, Server};

#[derive(Debug)]
struct Owner(CoreTarget);

impl Core for Owner {
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let (mut client, _) = self.0.connect_or_start().await?;
        client.call(method, params).await.map_err(|e| e.to_string())
    }

    fn read_file(&self, path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| e.to_string())
    }
}

#[tokio::main]
async fn main() {
    let target = CoreTarget::resolve().expect("TUMR's folder");
    let mut server = Server::new(Owner(target));
    server.mate = true;
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(reply) = server.handle(&message).await {
            println!("{reply}");
            let _ = std::io::stdout().flush();
        }
    }
}
