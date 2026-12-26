//! Limits of a run.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use fl_events::provider::ModelEvent;
use fl_events::run_result::BudgetKind;
use fl_events::{RunStopReason, Usage, UsagePrice};
use fl_ports::testing::FakeTool;
use fl_ports::{BudgetLimits, RunBudget};
use fl_session::SessionBudget;
use serde_json::json;

use crate::support::{Chat, Gate, Model, call};

fn used(input: u64, output: u64) -> Usage {
    Usage {
        input,
        output,
        ..Usage::default()
    }
}

fn price() -> UsagePrice {
    Arc::new(|usage| Some((usage.input + usage.output) as f64 / 1000.0))
}

#[test]
fn tokens_and_money_are_counted_and_limited() {
    let limits = BudgetLimits {
        max_tokens: Some(100),
        max_cost_usd: Some(0.05),
        max_wall_clock_ms: None,
    };
    let budget = SessionBudget::new(limits, Some(price()), None);
    budget.add(&used(30, 10), None);
    assert_eq!(budget.exhausted(), None);
    let view = budget.view();
    assert_eq!((view.spent.tokens, view.remaining.tokens), (40, Some(60)));
    budget.add(&used(10, 5), None);
    assert_eq!(budget.exhausted(), Some(BudgetKind::Cost));
    let reason = budget.stop_reason().unwrap();
    assert!(
        reason.contains("$0.06 of $0.05") || reason.contains("$0.05 of $0.05"),
        "{reason}"
    );

    let free = SessionBudget::new(limits, None, None);
    free.add(&used(60, 39), None);
    assert_eq!(
        free.exhausted(),
        None,
        "a cost without a price cannot count"
    );
    free.add(&used(1, 0), None);
    assert_eq!(free.exhausted(), Some(BudgetKind::Tokens));
    assert!(free.stop_reason().unwrap().contains("100 of 100 tokens"));
}

#[test]
fn a_request_without_a_price_makes_the_cost_unknown() {
    let budget = SessionBudget::new(BudgetLimits::default(), Some(Arc::new(|_| Some(2.0))), None);
    budget.add(&used(10, 0), None);
    let translation: fl_events::UsagePrice = Arc::new(|_| Some(0.25));
    budget.add(&used(20, 0), Some(&translation));
    let spent = budget.view().spent;
    assert_eq!((spent.cost_usd, spent.tokens), (Some(2.25), 30));
    let unknown: fl_events::UsagePrice = Arc::new(|_| None);
    budget.add(&used(1, 0), Some(&unknown));
    assert_eq!(budget.view().spent.cost_usd, None);
}

#[test]
fn a_run_counts_for_its_task_too() {
    let task = SessionBudget::new(BudgetLimits::default(), None, None);
    let run = SessionBudget::new(
        BudgetLimits::default(),
        Some(price()),
        Some(Arc::new(task.clone())),
    );
    run.add(&used(1000, 0), None);
    run.unavailable();
    let view = task.view();
    assert_eq!(view.spent.tokens, 1000);
    let accounting = view.accounting.unwrap();
    assert_eq!(accounting.known_cost_usd, Some(1.0));
    assert_eq!(accounting.missing_requests, 1);
}

#[tokio::test]
async fn the_time_ends_even_when_nothing_happens() {
    let limits = BudgetLimits {
        max_wall_clock_ms: Some(20),
        ..BudgetLimits::default()
    };
    let budget = SessionBudget::new(limits, None, None);
    let over = Gate::new();
    let end = over.clone();
    let armed = budget.arm(Box::new(move || {
        end.cancel();
    }));
    over.cancelled().await;
    assert_eq!(budget.exhausted(), Some(BudgetKind::WallClock));
    drop(armed);

    let quiet = SessionBudget::new(limits, None, None);
    let never = Gate::new();
    let end = never.clone();
    drop(quiet.arm(Box::new(move || {
        end.cancel();
    })));
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!never.is_aborted(), "a finished run needs no timer");
}

#[test]
fn a_limit_that_was_reached_stays_until_there_are_new_limits() {
    let now = Arc::new(AtomicI64::new(0));
    let clock = now.clone();
    let limits = BudgetLimits {
        max_wall_clock_ms: Some(60_000),
        ..BudgetLimits::default()
    };
    let clock = Arc::new(move || clock.load(Ordering::Relaxed));
    let budget = SessionBudget::with_clock(limits, None, None, clock);
    now.store(90_000, Ordering::Relaxed);
    assert_eq!(budget.exhausted(), Some(BudgetKind::WallClock));
    assert!(budget.stop_reason().unwrap().contains("1.5 of 1.0 min"));
    budget.set_limits(BudgetLimits::default());
    assert_eq!(budget.exhausted(), None);
}

#[tokio::test]
async fn a_chat_stops_at_its_tokens_before_the_next_request() {
    let model = Model::new(|n, _, _| {
        Box::pin(async move {
            let mut turn = call(&format!("c{n}"), "work", json!({}));
            turn.insert(
                0,
                ModelEvent::Usage {
                    provider: None,
                    model: None,
                    attempt_id: None,
                    usage: used(50, 10),
                },
            );
            Ok(turn)
        })
    });
    let work = Arc::new(FakeTool::new("work", "done"));
    let chat = Chat::with(&model, vec![work], |options, _| {
        options.budgets.max_tokens = Some(100);
    });
    let result = chat.run("go").await;
    assert_eq!(result.stop_reason, RunStopReason::Budget);
    assert!(
        result.summary.contains("120 of 100 tokens"),
        "{}",
        result.summary
    );
    assert_eq!(result.usage.input, 100);
    assert_eq!(model.requests().len(), 2);
    assert_eq!(chat.count("budget"), 2);
}

#[tokio::test]
async fn the_time_of_a_chat_ends_a_request_that_hangs() {
    let model = Model::held(&Gate::new(), &Gate::new());
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        options.budgets.max_wall_clock_ms = Some(30);
    });
    let result = chat.run("go").await;
    assert_eq!(result.stop_reason, RunStopReason::Budget);
    assert!(result.summary.contains("time limit"), "{}", result.summary);
    assert_eq!(chat.count("error"), 0);
}
