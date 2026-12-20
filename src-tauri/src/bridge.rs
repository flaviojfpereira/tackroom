//! Lets tests/window.mjs drive the real window against the real store, in a throwaway home folder.
use super::*;
use serde_json::{Value, json};
use std::io::{Read, Write};

fn answer(s: &Store, cmd: &str, args: &Value) -> Result<Value, String> {
    let text = |k: &str| args[k].as_str().unwrap_or_default().to_owned();
    let number = |k: &str| args[k].as_i64().unwrap_or(0);
    let request = || serde_json::from_value::<Request>(args["req"].clone()).map_err(error);
    Ok(match cmd {
        "snapshot" => json!(s.view(&text("scope"), number("profile"))?),
        "preview" => json!(s.preview(request()?)?),
        "manage" => json!(s.manage(&request()?)?),
        "confirm" => json!(s.confirm(number("token") as u32)?),
        "revision" => json!(s.revision(&text("scope"), number("id"), &text("path"))?),
        "choose_projects" => {
            let mut picked = vec![];
            for p in ["code/shop", "old/shop"].map(|p| s.roots.home.join(p)) {
                if p.is_dir() {
                    s.remember(&p)?;
                    picked.push(p);
                }
            }
            json!(picked)
        }
        "export_setup" => {
            let out = s.roots.home.join("setup.tackroom.json");
            let data = crate::export::export_json(
                s,
                number("profile"),
                args["includeSecrets"].as_bool().unwrap_or(false),
            )?;
            fs::write(&out, data).map_err(error)?;
            json!(out)
        }
        "import_setup" => {
            let src = s.roots.home.join("setup.tackroom.json");
            let raw = fs::read_to_string(&src).map_err(error)?;
            let id = crate::export::import_json(s, &raw, "")?;
            json!(id)
        }
        _ => Value::Null,
    })
}

#[test]
#[ignore = "started by tests/window.mjs"]
fn serve() {
    let home = PathBuf::from(std::env::var("TACKROOM_TEST_HOME").unwrap())
        .canonicalize()
        .unwrap();
    assert!(home.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let roots = Roots {
        claude: home.join(".claude"),
        codex: home.join(".codex"),
        copilot: home.join(".copilot"),
        home: home.clone(),
    };
    let db = rusqlite::Connection::open(home.join("test.sqlite3")).unwrap();
    let store = Store::new(roots, db, true).unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    println!("\nport {}", server.local_addr().unwrap().port());
    for stream in server.incoming() {
        let mut stream = stream.unwrap();
        let (mut data, mut chunk, mut total) = (vec![], [0; 65536], usize::MAX);
        while data.len() < total {
            let n = stream.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            data.extend_from_slice(&chunk[..n]);
            if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&data[..end]).to_lowercase();
                let size: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: ")?.parse().ok())
                    .unwrap_or(0);
                total = end + 4 + size;
            }
        }
        let body = data.split(|b| *b == b'\n').next_back().unwrap();
        let call: Value = serde_json::from_slice(body).unwrap();
        let cmd = call["cmd"].as_str().unwrap();
        let reply = match answer(&store, cmd, &call["args"]) {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "err": e }),
        }
        .to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .unwrap();
        if cmd == "quit" {
            return;
        }
    }
}
