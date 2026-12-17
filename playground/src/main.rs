//! 啟動本機網頁：`cargo run --release -p playground [埠號]`。只有這台電腦能連。
use playground::routes::handle;
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server};

const DEFAULT_PORT: u16 = 8016;
const WORKERS: usize = 4;

fn main() -> Result<(), String> {
    let port = match std::env::args().nth(1) {
        Some(text) => text.parse().map_err(|_| format!("埠號不正確：{text}"))?,
        None => DEFAULT_PORT,
    };
    let server = Server::http(("127.0.0.1", port))
        .map_err(|e| format!("無法使用埠號 {port}，可能已有程式在用：{e}"))?;
    println!("請用瀏覽器開啟 http://127.0.0.1:{port}（按 Ctrl+C 結束）");
    let server = Arc::new(server);
    let workers: Vec<_> = (0..WORKERS)
        .map(|_| {
            let server = Arc::clone(&server);
            std::thread::spawn(move || server.incoming_requests().for_each(answer))
        })
        .collect();
    for worker in workers {
        worker.join().map_err(|_| "處理請求的執行緒異常結束")?;
    }
    Ok(())
}

fn answer(request: Request) {
    let url = request.url().to_string();
    if *request.method() != Method::Get {
        return send(
            request,
            Response::from_string("只支援 GET").with_status_code(405),
        );
    }
    let reply = handle(&url);
    let response = Response::from_data(reply.body)
        .with_status_code(reply.status)
        .with_header(header("Content-Type", reply.content_type))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("Content-Security-Policy", "default-src 'self'"));
    send(request, response);
}

fn send<R: std::io::Read>(request: Request, response: Response<R>) {
    // 瀏覽器提早關閉連線時會失敗，不影響其他請求
    if let Err(e) = request.respond(response) {
        eprintln!("回應失敗：{e}");
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("固定的標頭必須正確")
}
