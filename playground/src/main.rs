//! 啟動本機網頁：`cargo run --release -p playground [埠號]`。只有這台電腦能連。
use playground::play::Room;
use playground::routes::{error, handle, handle_play, Reply};
use playground::training;
use std::io::Read;
use std::sync::{Arc, Mutex, PoisonError};
use tiny_http::{Header, Method, Request, Response, Server};

const DEFAULT_PORT: u16 = 8016;
const WORKERS: usize = 4;
const MAX_BODY: u64 = 10_000;

fn main() -> Result<(), String> {
    let port = match std::env::args().nth(1) {
        Some(text) => text.parse().map_err(|_| format!("埠號不正確：{text}"))?,
        None => DEFAULT_PORT,
    };
    let server = Server::http(("127.0.0.1", port))
        .map_err(|e| format!("無法使用埠號 {port}，可能已有程式在用：{e}"))?;
    println!("請用瀏覽器開啟 http://127.0.0.1:{port}（按 Ctrl+C 結束）");
    let server = Arc::new(server);
    let run = training::folder();
    let room = Arc::new(Mutex::new(Room::new(run.clone(), run.join("../play"))));
    let workers: Vec<_> = (0..WORKERS)
        .map(|_| {
            let server = Arc::clone(&server);
            let room = Arc::clone(&room);
            std::thread::spawn(move || {
                for request in server.incoming_requests() {
                    answer(request, &room);
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().map_err(|_| "處理請求的執行緒異常結束")?;
    }
    Ok(())
}

fn answer(mut request: Request, room: &Mutex<Room>) {
    let reply = route(&mut request, room);
    let response = Response::from_data(reply.body)
        .with_status_code(reply.status)
        .with_header(header("Content-Type", reply.content_type))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header(
            "Content-Security-Policy",
            "default-src 'self'; img-src 'self' data:",
        ));
    send(request, response);
}

fn route(request: &mut Request, room: &Mutex<Room>) -> Reply {
    let url = request.url().to_string();
    let body = match *request.method() {
        Method::Get => None,
        // 只收 JSON：其他網站的表單送不出這種內容，無法冒充使用者操作
        Method::Post if is_json(request) => {
            let mut body = Vec::new();
            let read = request.as_reader().take(MAX_BODY).read_to_end(&mut body);
            if let Err(e) = read {
                return error(400, &format!("讀取資料失敗：{e}"));
            }
            Some(body)
        }
        _ => return error(405, "不支援這種請求"),
    };
    if url.starts_with("/api/play") {
        // 對局只在完成後才存回，前一個請求異常結束也不會留下壞資料
        let mut room = room.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(reply) = handle_play(&mut room, &url, body.as_deref()) {
            return reply;
        }
    }
    match body {
        None => handle(&url),
        Some(_) => error(404, "沒有這個功能"),
    }
}

fn is_json(request: &Request) -> bool {
    let mut headers = request.headers().iter();
    headers
        .any(|h| h.field.equiv("Content-Type") && h.value.as_str().starts_with("application/json"))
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
