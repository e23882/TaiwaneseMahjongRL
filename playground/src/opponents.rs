//! 電腦對手：內建的簡單玩家，以及訓練過程中留下的各個版本。
use mahjong_engine::bots;
use mahjong_engine::claims::Action;
use mahjong_engine::features::{action_from_index, encode, encode_mask, ACTIONS, PLANES, SCALARS};
use mahjong_engine::game::Game;
use mahjong_engine::tiles::KINDS;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub const SIMPLE: &str = "greedy";

/// 可以選的訓練版本。
#[derive(Serialize)]
pub struct Version {
    pub key: String,
    pub iteration: u64,
    pub hours: Option<f64>,
}

/// 由新到舊。
pub fn versions(run: &Path) -> Result<Vec<Version>, String> {
    let metrics = crate::training::read(&run.join("metrics.jsonl"))?;
    let folder = run.join("snapshots");
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let files = std::fs::read_dir(&folder).map_err(|e| format!("讀不到歷史版本：{e}"))?;
    let mut found: Vec<Version> = files
        .filter_map(|file| {
            let path = file.ok()?.path();
            let key = path.file_stem()?.to_str()?.to_string();
            let iteration = key.parse().ok()?;
            let row = metrics
                .iter()
                .find(|r| r["iteration"].as_u64() == Some(iteration));
            let is_model = path.extension().is_some_and(|e| e == "pt");
            is_model.then(|| Version {
                key,
                iteration,
                hours: row.and_then(|r| r["hours"].as_f64()),
            })
        })
        .collect();
    found.sort_by_key(|v| std::cmp::Reverse(v.iteration));
    Ok(found)
}

/// 出牌的 Python 程式，第一次用到時才啟動。
pub struct Opponents {
    run: PathBuf,
    process: Option<Process>,
}

struct Process {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Opponents {
    pub fn new(run: PathBuf) -> Self {
        Self { run, process: None }
    }

    pub fn exists(&self, who: &str) -> Result<bool, String> {
        Ok(who == SIMPLE || versions(&self.run)?.iter().any(|v| v.key == who))
    }

    pub fn choose(&mut self, who: &str, game: &Game) -> Result<Action, String> {
        if who == SIMPLE {
            return Ok(bots::greedy(game, &mut fastrand::Rng::new()));
        }
        let reply = self.consult(who, game)?;
        let index = reply["action"].as_u64().ok_or("AI 的回覆格式不正確")?;
        action_from_index(game, index as usize)
            .ok_or_else(|| format!("AI 選了不合法的動作 {index}"))
    }

    /// 訓練版本 `who` 對每個合法動作給的機率，由高到低。
    pub fn weigh(&mut self, who: &str, game: &Game) -> Result<Vec<(Action, f64)>, String> {
        if who == SIMPLE {
            return Err("簡單玩家不是 AI，沒有機率可看".into());
        }
        let reply = self.consult(who, game)?;
        let options = reply["options"].as_array().ok_or("AI 的回覆格式不正確")?;
        options
            .iter()
            .map(|option| {
                let index = option["action"].as_u64().ok_or("AI 的回覆格式不正確")?;
                let chance = option["probability"]
                    .as_f64()
                    .ok_or("AI 的回覆格式不正確")?;
                let action = action_from_index(game, index as usize)
                    .ok_or_else(|| format!("AI 給了不合法的動作 {index}"))?;
                Ok((action, chance))
            })
            .collect()
    }

    /// 最新的訓練版本。
    pub fn newest(&self) -> Result<String, String> {
        let newest = versions(&self.run)?.into_iter().next();
        newest
            .map(|v| v.key)
            .ok_or_else(|| "還沒有訓練版本，練滿 1 小時後才會有".into())
    }

    fn consult(&mut self, who: &str, game: &Game) -> Result<Value, String> {
        let mut planes = vec![0u8; PLANES * KINDS];
        let mut scalars = vec![0f32; SCALARS];
        let mut mask = vec![false; ACTIONS];
        encode(game, &mut planes, &mut scalars);
        encode_mask(game, &mut mask);
        let request = json!({ "version": who, "planes": planes, "scalars": scalars, "mask": mask });
        let reply = self.ask(&request)?;
        match reply["error"].as_str() {
            Some(message) => Err(format!("AI 無法出牌：{message}")),
            None => Ok(reply),
        }
    }

    fn ask(&mut self, request: &Value) -> Result<Value, String> {
        let mut process = match self.process.take() {
            Some(running) => running,
            None => Process::start(&self.run)?,
        };
        // 失敗時丟棄這個程序，下次重新啟動
        let reply = process.exchange(request)?;
        self.process = Some(process);
        Ok(reply)
    }
}

impl Process {
    fn start(run: &Path) -> Result<Self, String> {
        let trainer = Path::new(env!("CARGO_MANIFEST_DIR")).join("../trainer");
        let python = trainer.join(".venv/Scripts/python.exe");
        let mut child = Command::new(python)
            .args(["-X", "utf8", "-m", "mahjong_rl.serve", "--run"])
            .arg(run)
            .current_dir(&trainer)
            .env("CUDA_VISIBLE_DEVICES", "-1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("無法啟動 AI，請確認 trainer/.venv 已安裝：{e}"))?;
        let input = child.stdin.take().ok_or("無法連接 AI 程式")?;
        let output = child.stdout.take().ok_or("無法連接 AI 程式")?;
        Ok(Self {
            child,
            input,
            output: BufReader::new(output),
        })
    }

    fn exchange(&mut self, request: &Value) -> Result<Value, String> {
        let failed = |e: std::io::Error| format!("AI 程式中斷，請再試一次：{e}");
        writeln!(self.input, "{request}").map_err(failed)?;
        self.input.flush().map_err(failed)?;
        let mut line = String::new();
        self.output.read_line(&mut line).map_err(failed)?;
        serde_json::from_str(&line).map_err(|_| "AI 程式沒有回覆，請再試一次".to_string())
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // 已經結束時會失敗，不影響結果
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
