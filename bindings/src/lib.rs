//! 給 Python 訓練程式使用的環境：同時推進大量牌局。
use mahjong_engine::bots::greedy;
use mahjong_engine::features::*;
use mahjong_engine::game::{Game, Phase, Setup};
use mahjong_engine::match_state::Match;
use mahjong_engine::rules::Rules;
use mahjong_engine::tiles::KINDS;
use numpy::ndarray::{Array1, Array2, Array3};
use numpy::{IntoPyArray, PyReadonlyArray1};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use rayon::prelude::*;

/// 單局練習時隨機給的連莊數上限。
const PRACTICE_STREAK: u32 = 3;

struct Table {
    state: Match,
    game: Game,
    /// 以下供觀看：這局開始前的狀態、發牌種子、做過的動作，以及上一局的結果。
    before: Match,
    deal_seed: u64,
    actions: Vec<u8>,
    previous: Option<(u8, i8, i32)>,
    rng: fastrand::Rng,
    /// 打完一局就結束，而不是打完一將。
    single: bool,
    done: bool,
}

/// 一桌的現況：（是否打完、圈風、莊家、連莊數、四家點數、第幾局、發牌種子、做過的動作、上一局的結果種類與贏家與台數）。
type Snapshot = (
    bool,
    u8,
    u8,
    u32,
    [i32; 4],
    u32,
    u64,
    Vec<u32>,
    Option<(u8, i8, i32)>,
);

/// 一局的結果：（牌桌、莊家、連莊數、結果種類、贏家、付錢的人、手牌台數、整將是否中止、四家點數）。
type HandRow = (usize, u8, u32, u8, i8, i8, i32, bool, [i32; 4]);

impl Table {
    fn new(seed: u64, single: bool) -> Self {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut state = Match::new(Rules::default(), rng.u8(0..4));
        if single {
            state = Match {
                round_wind: rng.u8(0..4),
                streak: rng.u32(0..=PRACTICE_STREAK),
                ..state
            };
        }
        let deal_seed = rng.u64(..);
        Self {
            state,
            game: state.deal(deal_seed),
            before: state,
            deal_seed,
            actions: Vec::with_capacity(128),
            previous: None,
            rng,
            single,
            done: false,
        }
    }

    /// 記錄已結束的局並發下一局，直到有人需要做決定或整桌結束。
    fn settle(&mut self, index: usize, rows: &mut Vec<HandRow>) {
        while let Some(&result) = self.game.result() {
            let Setup { dealer, streak, .. } = self.game.setup();
            let seat = |s: Option<usize>| s.map_or(-1, |s| s as i8);
            self.state = self
                .state
                .advance(result.payments, result.winner.map(|w| w as u8));
            self.done = self.single || self.state.finished();
            rows.push((
                index,
                dealer,
                streak,
                result.outcome as u8,
                seat(result.winner),
                seat(result.payer),
                result.tai.total(),
                !self.single && self.state.aborted(),
                result.payments,
            ));
            if self.done {
                return;
            }
            self.previous = Some((
                result.outcome as u8,
                seat(result.winner),
                result.tai.total(),
            ));
            self.before = self.state;
            self.deal_seed = self.rng.u64(..);
            self.actions.clear();
            self.game = self.state.deal(self.deal_seed);
        }
    }
}

#[pyclass]
struct Tables {
    tables: Vec<Table>,
    /// 還在進行的牌桌；觀察與動作都依這個順序。
    active: Vec<usize>,
    pool: rayon::ThreadPool,
    /// 開局就結束的局（七搶一），下次 `step` 時一併回報。
    early: Vec<HandRow>,
}

#[pymethods]
impl Tables {
    /// 每個種子開一桌；種子相同則發的牌完全相同。
    #[new]
    fn new(seeds: Vec<u64>, single: bool, threads: usize) -> PyResult<Self> {
        if seeds.is_empty() || threads == 0 {
            return Err(PyValueError::new_err("牌桌數與執行緒數必須大於 0"));
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .map_err(|e| PyValueError::new_err(format!("無法建立執行緒：{e}")))?;
        let mut tables: Vec<Table> = seeds.iter().map(|&s| Table::new(s, single)).collect();
        let mut early = Vec::new();
        tables
            .iter_mut()
            .enumerate()
            .for_each(|(i, t)| t.settle(i, &mut early));
        let active = (0..tables.len()).filter(|&i| !tables[i].done).collect();
        Ok(Self {
            tables,
            active,
            pool,
            early,
        })
    }

    fn __len__(&self) -> usize {
        self.active.len()
    }

    /// 進行中的牌桌與輪到的座位。
    fn actors<'py>(&self, py: Python<'py>) -> (Bound<'py, PyAny>, Bound<'py, PyAny>) {
        let seats: Vec<i64> = self
            .games()
            .map(|g| g.actor().expect("進行中") as i64)
            .collect();
        let tables: Vec<i64> = self.active.iter().map(|&i| i as i64).collect();
        (
            Array1::from(tables).into_pyarray(py).into_any(),
            Array1::from(seats).into_pyarray(py).into_any(),
        )
    }

    /// 回傳 planes、scalars、mask；`oracle` 為真時另含訓練評分用的 oracle_planes、oracle_scalars。
    fn observe<'py>(&self, py: Python<'py>, oracle: bool) -> PyResult<Bound<'py, PyDict>> {
        let n = self.active.len();
        let games: Vec<&Game> = self.games().collect();
        let mut planes = vec![0u8; n * PLANES * KINDS];
        let mut scalars = vec![0f32; n * SCALARS];
        let mut mask = vec![false; n * ACTIONS];
        let extra = if oracle { n } else { 0 };
        let mut oracle_planes = vec![0u8; extra * ORACLE_PLANES * KINDS];
        let mut oracle_scalars = vec![0f32; extra * ORACLE_SCALARS];
        py.detach(|| {
            self.pool.install(|| {
                planes
                    .par_chunks_mut(PLANES * KINDS)
                    .zip(scalars.par_chunks_mut(SCALARS))
                    .zip(mask.par_chunks_mut(ACTIONS))
                    .zip(&games)
                    .for_each(|(((p, s), m), game)| {
                        encode(game, p, s);
                        encode_mask(game, m);
                    });
                oracle_planes
                    .par_chunks_mut(ORACLE_PLANES * KINDS)
                    .zip(oracle_scalars.par_chunks_mut(ORACLE_SCALARS))
                    .zip(&games)
                    .for_each(|((p, s), game)| encode_oracle(game, p, s));
            })
        });
        let out = PyDict::new(py);
        out.set_item("planes", cube(n, PLANES, planes).into_pyarray(py))?;
        out.set_item("scalars", grid(n, SCALARS, scalars).into_pyarray(py))?;
        out.set_item("mask", grid(n, ACTIONS, mask).into_pyarray(py))?;
        if oracle {
            out.set_item(
                "oracle_planes",
                cube(n, ORACLE_PLANES, oracle_planes).into_pyarray(py),
            )?;
            out.set_item(
                "oracle_scalars",
                grid(n, ORACLE_SCALARS, oracle_scalars).into_pyarray(py),
            )?;
        }
        Ok(out)
    }

    /// 每張進行中的牌桌各執行一個動作，回傳這一步結束的局。
    fn step(
        &mut self,
        py: Python<'_>,
        actions: PyReadonlyArray1<'_, i64>,
    ) -> PyResult<Vec<HandRow>> {
        let actions = actions.as_slice()?;
        if actions.len() != self.active.len() {
            return Err(PyValueError::new_err(format!(
                "需要 {} 個動作，收到 {}",
                self.active.len(),
                actions.len()
            )));
        }
        let mut chosen = vec![None; self.tables.len()];
        for (&index, &action) in self.active.iter().zip(actions) {
            chosen[index] = Some(action);
        }
        let results: Result<Vec<Vec<HandRow>>, String> = py.detach(|| {
            self.pool.install(|| {
                self.tables
                    .par_iter_mut()
                    .zip(chosen)
                    .enumerate()
                    .with_min_len(16)
                    .map(|(index, (table, action))| {
                        let Some(action) = action else {
                            return Ok(Vec::new());
                        };
                        let found = usize::try_from(action)
                            .ok()
                            .and_then(|a| action_from_index(&table.game, a))
                            .ok_or_else(|| format!("第 {index} 桌不能做動作 {action}"))?;
                        table.game = table.game.apply(found)?;
                        table.actions.push(action as u8);
                        let mut rows = Vec::new();
                        table.settle(index, &mut rows);
                        Ok(rows)
                    })
                    .collect()
            })
        });
        let rows = results.map_err(PyValueError::new_err)?;
        let tables = &self.tables;
        self.active.retain(|&i| !tables[i].done);
        Ok(self
            .early
            .drain(..)
            .chain(rows.into_iter().flatten())
            .collect())
    }

    /// 前 `limit` 桌的現況，足以讓 playground 重現整局。打完的桌停在最後一局。
    fn snapshot(&self, limit: usize) -> Vec<Snapshot> {
        let describe = |t: &Table| {
            let b = &t.before;
            let actions = t.actions.iter().map(|&a| a as u32).collect();
            (
                t.done,
                b.round_wind,
                b.dealer,
                b.streak,
                b.scores,
                b.hands_played,
                t.deal_seed,
                actions,
                t.previous,
            )
        };
        self.tables.iter().take(limit).map(describe).collect()
    }

    /// 只求湊牌的簡單玩家在每張進行中牌桌會選的動作。
    fn greedy_actions<'py>(&mut self, py: Python<'py>) -> Bound<'py, PyAny> {
        let mut actions = Vec::with_capacity(self.active.len());
        for &index in &self.active {
            let table = &mut self.tables[index];
            let action = greedy(&table.game, &mut table.rng);
            actions.push(action_index(&table.game, action) as i64);
        }
        Array1::from(actions).into_pyarray(py).into_any()
    }

    /// 第 `row` 個進行中牌桌的觀察內容，供外部考官程式使用。座位以輪到的玩家為準。
    fn describe<'py>(&self, py: Python<'py>, row: usize) -> PyResult<Bound<'py, PyDict>> {
        let index = *self
            .active
            .get(row)
            .ok_or_else(|| PyValueError::new_err("沒有這張牌桌"))?;
        let game = &self.tables[index].game;
        let seen = game.observe(game.actor().expect("進行中"));
        let melds: Vec<Vec<(String, Option<u8>)>> = seen
            .melds
            .iter()
            .map(|melds| {
                melds
                    .iter()
                    .map(|m| (format!("{:?}", m.kind), m.known_tile()))
                    .collect()
            })
            .collect();
        let discards: Vec<(u8, u8, bool)> = seen
            .discards
            .iter()
            .map(|d| (d.seat, d.tile, d.claimed))
            .collect();
        let out = PyDict::new(py);
        out.set_item("hand", seen.hand.to_vec())?;
        out.set_item("melds", melds)?;
        out.set_item("discards", discards)?;
        out.set_item("draws_left", seen.draws_left)?;
        out.set_item("offered", seen.offered.map(|d| d.tile))?;
        out.set_item("claiming", matches!(game.phase(), Phase::Claim { .. }))?;
        Ok(out)
    }
}

impl Tables {
    fn games(&self) -> impl Iterator<Item = &Game> {
        self.active.iter().map(|&i| &self.tables[i].game)
    }
}

fn grid<T>(n: usize, width: usize, data: Vec<T>) -> Array2<T> {
    Array2::from_shape_vec((n, width), data).expect("大小在配置時已固定")
}

fn cube<T>(n: usize, planes: usize, data: Vec<T>) -> Array3<T> {
    Array3::from_shape_vec((n, planes, KINDS), data).expect("大小在配置時已固定")
}

#[pymodule]
fn mahjong_env(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Tables>()?;
    m.add("PLANES", PLANES)?;
    m.add("SCALARS", SCALARS)?;
    m.add("ORACLE_PLANES", ORACLE_PLANES)?;
    m.add("ORACLE_SCALARS", ORACLE_SCALARS)?;
    m.add("ACTIONS", ACTIONS)?;
    Ok(())
}
