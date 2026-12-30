use std::fmt::Write;

pub const ORDER: [&str; 4] = ["Swift", "Rust", "Rust", "Swift"];
pub const BURSTS: usize = 12;
pub const BURST_LEN: usize = 20;
pub const STREAM: usize = 720;
pub const TOTAL: usize = BURSTS * BURST_LEN + STREAM;

pub fn input(index: usize) -> i32 {
    let direction = if index / BURST_LEN % 2 == 0 { 1 } else { -1 };
    direction
        * if index < BURSTS * BURST_LEN {
            1
        } else {
            [1, 1, 2, 4, 2, 1][index % 6]
        }
}

pub struct Timing {
    pub output: i64,
    pub micros: f64,
}

#[derive(Default)]
pub struct Usage {
    pub wall_s: f64,
    pub cpu_s: f64,
    pub memory_mib: Vec<f64>,
    pub rss_mib: Vec<f64>,
}

impl Usage {
    fn cpu(&self) -> f64 {
        100.0 * self.cpu_s / self.wall_s
    }
}

#[derive(Default)]
pub struct Round {
    pub idle: Usage,
    pub busy: Usage,
    pub packets: Vec<Timing>,
}

fn percentile(values: &[f64], p: usize) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    sorted[(sorted.len() * p).div_ceil(100) - 1]
}

impl Round {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.packets.len() != TOTAL {
            return Err("事件数量不完整。");
        }
        for (i, t) in self.packets.iter().enumerate() {
            if t.output != i64::from(-5 * input(i).signum()) {
                return Err("检测到方向或步长错误，请检查滚轮权限、5 行设置及其他滚轮软件。");
            }
            if t.micros <= 0.0 || !t.micros.is_finite() {
                return Err("事件时间戳无效。");
            }
        }
        for u in [&self.idle, &self.busy] {
            if !(u.wall_s > 0. && u.cpu_s >= 0.) || u.memory_mib.is_empty() || u.rss_mib.is_empty()
            {
                return Err("进程统计不完整。");
            }
        }
        Ok(())
    }

    pub fn csv(&self, index: usize) -> String {
        let mut csv = String::new();
        for (i, t) in self.packets.iter().enumerate() {
            let phase = if i >= BURSTS * BURST_LEN {
                "stream"
            } else if i % BURST_LEN == 0 {
                "first"
            } else {
                "burst"
            };
            writeln!(
                csv,
                "{},{},{phase},{i},{},{},{:.3}",
                index + 1,
                ORDER[index],
                input(i),
                t.output,
                t.micros
            )
            .unwrap();
        }
        csv
    }
}

fn stats(a: &Round, b: &Round) -> [f64; 9] {
    let mut first = vec![];
    let mut stream = vec![];
    for round in [a, b] {
        for (i, t) in round.packets.iter().enumerate() {
            if i >= BURSTS * BURST_LEN {
                stream.push(t.micros);
            } else if i % BURST_LEN == 0 {
                first.push(t.micros);
            }
        }
    }
    let phase = |a: &Usage, b: &Usage| {
        let cpu = (a.cpu_s + b.cpu_s) * 100. / (a.wall_s + b.wall_s);
        let mem = [&a.memory_mib[..], &b.memory_mib[..]].concat();
        let rss = [&a.rss_mib[..], &b.rss_mib[..]].concat();
        [cpu, percentile(&mem, 50), percentile(&rss, 50)]
    };
    let idle = phase(&a.idle, &b.idle);
    let busy = phase(&a.busy, &b.busy);
    [
        idle[0],
        busy[0],
        idle[1],
        busy[1],
        idle[2],
        busy[2],
        percentile(&first, 50),
        percentile(&stream, 50),
        percentile(&stream, 95),
    ]
}

pub fn summary(rounds: &[Round]) -> Result<String, &'static str> {
    if rounds.len() != ORDER.len() {
        return Err("对测未完成。");
    }
    for round in rounds {
        round.validate()?;
    }
    let swift = stats(&rounds[0], &rounds[3]);
    let rust = stats(&rounds[1], &rounds[2]);
    let mut text = String::from(
        "# WheelKit 同机对测\n\n两版各 1,920 次滚动，方向与步长全部正确。差值为 Rust 减去 Swift，相对变化以 Swift 为基准。负数表示 Rust 数值更低，空闲 CPU 接近零时请看绝对差值。\n\n| 指标 | Swift | Rust | 差值 | 相对变化 |\n|---|---:|---:|---:|---:|\n",
    );
    let labels = [
        "空闲 CPU (%)",
        "滚动 CPU (%)",
        "空闲内存占用 (MiB)",
        "滚动内存占用 (MiB)",
        "空闲 RSS (MiB)",
        "滚动 RSS (MiB)",
        "首格 P50 (μs)",
        "连续滚动 P50 (μs)",
        "连续滚动 P95 (μs)",
    ];
    for (i, (a, b)) in swift.iter().zip(rust).enumerate() {
        let change = if *a < 0.001 {
            "—".to_string()
        } else {
            format!("{:+.1}%", (b - a) / a * 100.)
        };
        writeln!(
            text,
            "| {} | {:.3} | {:.3} | {:+.3} | {change} |",
            labels[i],
            a,
            b,
            b - a
        )
        .unwrap();
    }
    text.push_str("\n## 分轮数据\n\n| 轮次 | 版本 | 空闲 CPU (%) | 滚动 CPU (%) | 滚动内存 (MiB) | 连续滚动 P95 (μs) |\n|---:|---|---:|---:|---:|---:|\n");
    for (i, r) in rounds.iter().enumerate() {
        let tail: Vec<_> = r.packets[BURSTS * BURST_LEN..]
            .iter()
            .map(|t| t.micros)
            .collect();
        writeln!(
            text,
            "| {} | {} | {:.3} | {:.3} | {:.3} | {:.3} |",
            i + 1,
            ORDER[i],
            r.idle.cpu(),
            r.busy.cpu(),
            percentile(&r.busy.memory_mib, 50),
            percentile(&tail, 95)
        )
        .unwrap();
    }
    text.push_str("\n## 口径\n\n每轮重新启动完整应用，使用登录启动事件、反转和每格 5 行。预热后静置 15 秒，再测 12 组各 20 次的 60 Hz 短滚动，每组前停 600 ms。最后以 80 Hz 为目标发送 720 次连续滚动。\n\nCPU 以单个逻辑核心为 100%，差值为百分点。内存为进程物理占用（phys_footprint）采样中位数，另列 RSS。CPU 和内存只统计被测进程。每个版本汇总 24 个首格与 1,440 个持续滚动样本。延迟从模拟事件进入 HID 事件监听到通过会话末端监听为止，包含系统调度，不含鼠标硬件、屏幕刷新或目标应用渲染。小差异请结合分轮波动判断。\n");
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Round {
        let usage = || Usage {
            wall_s: 10.,
            cpu_s: 0.1,
            memory_mib: vec![20., 21.],
            rss_mib: vec![25.],
        };
        Round {
            idle: usage(),
            busy: usage(),
            packets: (0..TOTAL)
                .map(|i| Timing {
                    output: i64::from(-5 * input(i).signum()),
                    micros: if i < BURST_LEN * BURSTS { 320. } else { 210. },
                })
                .collect(),
        }
    }

    #[test]
    fn workload_is_balanced_and_uses_both_directions() {
        assert_eq!(TOTAL, 960);
        let r = fixture();
        assert_eq!(r.csv(0).lines().count(), 960);
        assert_eq!(r.csv(0).matches(",first,").count(), 12);
        assert_eq!(r.csv(1).matches(",Rust,stream,").count(), 720);
        assert_eq!((0..TOTAL).map(input).sum::<i32>(), 0);
    }

    #[test]
    fn report_uses_pooled_time_and_separates_first_ticks() {
        let mut rounds: Vec<_> = (0..4).map(|_| fixture()).collect();
        rounds[1].busy.wall_s = 30.;
        let text = summary(&rounds).unwrap();
        assert!(text.contains("滚动 CPU (%) | 1.000 | 0.500 | -0.500 | -50.0%"));
        assert!(text.contains("首格 P50 (μs) | 320.000"));
        assert!(text.contains("连续滚动 P95 (μs) | 210.000"));
        assert_eq!(
            percentile(&(1..=100).rev().map(f64::from).collect::<Vec<_>>(), 95),
            95.
        );
    }

    #[test]
    fn refuse_partial_or_wrong_results() {
        let mut rounds: Vec<_> = (0..4).map(|_| fixture()).collect();
        assert!(summary(&rounds[..3]).is_err());
        rounds[1].packets[0].output = 5;
        assert!(summary(&rounds).is_err());
        rounds[1].packets[0].output = -4;
        assert!(summary(&rounds).is_err());
        rounds[1] = fixture();
        rounds[2].packets.pop();
        assert!(summary(&rounds).is_err());
    }
}
