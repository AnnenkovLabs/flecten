use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fl_agent_context::{PacedClock, TimeSource};
use fl_base::time::local_date_time;
use fl_ports::{BudgetLimits, ClockView, Pace, PaceMode, RunClock};
use fl_proto::reasoning_effort::ReasoningEffort;

const NOW: i64 = 1_797_635_040_000;

struct Time(Arc<AtomicU64>);

impl Time {
    fn new(start: u64) -> Self {
        Self(Arc::new(AtomicU64::new(start)))
    }

    fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::Relaxed);
    }

    fn clock(&self, mode: Option<PaceMode>, seconds: Option<f64>, max: Option<u64>) -> PacedClock {
        let now = self.0.clone();
        let time = TimeSource {
            monotonic: Arc::new(move || now.load(Ordering::Relaxed)),
            wall: Arc::new(|| NOW),
        };
        PacedClock::with_time(Pace { mode, seconds }, max, time)
    }
}

fn at(seconds: i64) -> String {
    local_date_time(NOW + seconds * 1000)
}

fn wall(ms: Option<u64>) -> BudgetLimits {
    BudgetLimits {
        max_wall_clock_ms: ms,
        ..BudgetLimits::default()
    }
}

#[test]
fn a_limit_sets_the_deadline_and_only_a_sprint_sets_the_pace() {
    let time = Time::new(0);
    let limited = time.clock(None, Some(10_800.0), None);
    let high = Some(ReasoningEffort::High);
    assert_eq!(limited.effort(high, None), high);
    assert!(limited.stamp().contains("left=3h0m, mode=standard"));
    let brief = limited.brief().unwrap();
    assert!(brief.contains(&format!("may take up to 3 hours, until {}", at(10_800))));
    assert!(brief.contains("not a request to hurry"));

    let sprint = time.clock(Some(PaceMode::Sprint), Some(300.0), None);
    let brief = sprint.brief().unwrap();
    assert!(brief.contains("## Sprint"));
    assert!(brief.contains(&format!("within 5 minutes, by {}", at(300))));
    assert!(!brief.contains("stops this run"));
    assert_eq!(time.clock(None, None, None).brief(), None);
}

#[test]
fn a_child_keeps_the_pace_and_the_target() {
    let time = Time::new(0);
    let parent = time.clock(Some(PaceMode::Sprint), Some(300.0), None);
    time.set(100_000);
    let child = parent.child();
    let expected = ClockView {
        mode: PaceMode::Sprint,
        elapsed_ms: 0,
        left_ms: Some(200_000),
        over_ms: None,
    };
    assert_eq!(child.view(), expected);
    time.set(300_000);
    assert_eq!(child.view().left_ms, Some(0));
    assert_eq!(parent.child().view().left_ms, Some(0));
    assert_eq!(time.clock(None, None, None).child().view().left_ms, None);
}

#[test]
fn a_sprint_runs_past_its_target_until_the_ceiling() {
    let time = Time::new(0);
    let sprint = time.clock(Some(PaceMode::Sprint), Some(300.0), None);
    let capped = time.clock(Some(PaceMode::Sprint), Some(300.0), Some(600_000));
    let stop = format!("stops this run at {}", at(600));
    assert!(capped.brief().unwrap().contains(&stop));
    time.set(335_000);
    assert_eq!(sprint.stop_ms(), None);
    assert_eq!(sprint.limits(wall(None)), wall(None));
    assert!(sprint.stamp().contains("left=0s, over=35s, mode=sprint"));
    let brief = sprint.child().brief().unwrap();
    assert!(brief.contains("The target time has already passed"));
    assert_eq!(capped.limits(wall(None)), wall(Some(265_000)));
    assert_eq!(capped.child().stop_ms(), Some(265_000));
}

#[test]
fn one_deadline_holds_and_shorter_budgets_win() {
    let time = Time::new(1_000);
    let clock = time.clock(Some(PaceMode::Sprint), None, Some(120_000));
    time.set(43_000);
    assert_eq!(
        clock.stamp(),
        format!(
            "[time: now={}, elapsed=42s, left=1m18s, mode=sprint]",
            at(0)
        )
    );
    assert_eq!(clock.limits(wall(None)), wall(Some(78_000)));
    assert_eq!(clock.limits(wall(Some(200))), wall(Some(200)));
    use ReasoningEffort::{High, Low, Medium, None as Off};
    assert_eq!(clock.effort(Some(High), Some(&[Off, Low, High])), Some(Low));
    assert_eq!(clock.effort(Some(Low), Some(&[Low, Medium])), Some(Low));
    assert_eq!(clock.effort(Some(High), Some(&[])), Some(High));
    assert_eq!(clock.effort(None, None), None);
    time.set(123_000);
    assert_eq!(clock.view().left_ms, Some(0));
    assert_eq!(clock.limits(wall(None)), wall(Some(0)));
    let short = time.clock(None, Some(30.0), Some(5_000));
    assert!(short.stamp().contains("left=5s"));
    let free = time.clock(None, None, None);
    assert!(free.stamp().contains("left=unlimited, mode=standard"));
}
