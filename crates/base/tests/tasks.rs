use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::task::TaskScope;
use fl_base::{
    Abort, Code, Error, KeyedSerializer, Serializer, abortable, abortable_detached, codes,
};
use tokio::time::{Instant, sleep};

const BUDGET: Code = Code::new("budget");

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[tokio::test(start_paused = true)]
async fn an_abort_carries_the_first_reason_to_its_children() {
    let parent = Abort::new();
    let child = parent.child();
    let other = Abort::new();
    let any = Abort::any(&[other.clone(), child.clone()]);
    child.cancel();
    assert!(!parent.is_aborted() && !other.is_aborted() && any.is_aborted());

    let next = parent.child();
    parent.abort(Error::new(BUDGET, "spent"));
    parent.cancel();
    assert_eq!(next.cancelled().await.code, BUDGET);
    assert_eq!(
        any.reason().map(|reason| reason.code),
        Some(codes::CANCELLED)
    );
}

#[tokio::test(start_paused = true)]
async fn a_deadline_stops_children_and_waiting() {
    let parent = Abort::new().with_timeout(ms(1500));
    let child = parent.child().with_timeout(ms(9000));
    assert!(child.reason().is_none());
    let started = Instant::now();
    let error = child.sleep(ms(5000)).await.unwrap_err();
    assert_eq!(
        (error.code, error.message.as_str()),
        (codes::TIMEOUT, "timed out after 1.5 s")
    );
    assert_eq!(started.elapsed(), ms(1500));
    assert!(parent.is_aborted());
}

#[tokio::test(start_paused = true)]
async fn stopped_work_is_dropped_and_detached_work_goes_on() {
    let ended = Arc::new(AtomicU32::new(0));
    let work = |ended: Arc<AtomicU32>| {
        Box::pin(async move {
            sleep(ms(100)).await;
            ended.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })
    };
    let soon = || Abort::timeout(ms(10));
    assert!(abortable(work(ended.clone()), &soon()).await.is_err());
    sleep(ms(200)).await;
    assert_eq!(ended.load(Ordering::Relaxed), 0);
    assert!(
        abortable_detached("test", work(ended.clone()), &soon())
            .await
            .is_err()
    );
    sleep(ms(200)).await;
    assert_eq!(ended.load(Ordering::Relaxed), 1);
}

#[tokio::test(start_paused = true)]
async fn queued_work_keeps_the_order_of_the_calls() {
    let queue = Serializer::new();
    let log = Arc::new(Mutex::new(Vec::new()));
    let work = |name: &'static str, wait: u64| {
        let log = Arc::clone(&log);
        Box::pin(async move {
            sleep(ms(wait)).await;
            log.lock().unwrap().push(name);
            Ok(name)
        })
    };
    let stopped = Abort::new();
    let first = queue.run("a", work("first", 50), &Abort::new());
    let skipped = queue.run("b", work("skipped", 1), &stopped);
    let failed = queue.run::<()>(
        "c",
        Box::pin(async { Err(Error::invalid("no")) }),
        &Abort::new(),
    );
    let last = queue.run("d", work("last", 1), &Abort::new());
    stopped.cancel();
    // The one awaited first is not the one that runs first.
    assert_eq!(last.await.unwrap(), "last");
    assert_eq!(first.await.unwrap(), "first");
    assert!(skipped.await.unwrap_err().is_cancelled());
    assert_eq!(failed.await.unwrap_err().code, codes::INVALID_INPUT);
    assert_eq!(*log.lock().unwrap(), ["first", "last"]);
}

#[tokio::test(start_paused = true)]
async fn a_stopped_caller_leaves_its_running_work_in_the_queue() {
    let queues = KeyedSerializer::new();
    let abort = Abort::timeout(ms(10));
    let slow = queues.run(
        "key",
        "slow",
        Box::pin(async {
            sleep(ms(100)).await;
            Ok(())
        }),
        &abort,
    );
    let started = Instant::now();
    assert!(slow.await.is_err());
    assert_eq!(started.elapsed(), ms(10));
    drop(queues.turn("other", &Abort::new()).await.unwrap());
    assert_eq!(started.elapsed(), ms(10));
    queues.settled("key").await;
    assert_eq!(started.elapsed(), ms(100));
}

#[tokio::test(start_paused = true)]
async fn a_scope_stops_joins_and_survives_a_panic() {
    let scope = TaskScope::new(&Abort::new());
    let ended = Arc::new(AtomicU32::new(0));
    let (abort, count) = (scope.abort().clone(), Arc::clone(&ended));
    scope.spawn(
        "polite",
        Box::pin(async move {
            abort.cancelled().await;
            count.fetch_add(1, Ordering::Relaxed);
        }),
    );
    scope.spawn("stuck", Box::pin(std::future::pending()));
    scope.spawn("broken", Box::pin(async { panic!("on purpose") }));
    let started = Instant::now();
    scope.dispose(ms(500)).await;
    assert_eq!(
        (ended.load(Ordering::Relaxed), started.elapsed()),
        (1, ms(500))
    );

    let lost = fl_base::task::detached::<()>("lost", Box::pin(async { panic!("on purpose") }));
    assert_eq!(lost.await.unwrap_err().code, codes::INTERNAL);
}

#[test]
fn an_error_keeps_what_callers_decide_on() {
    let error = Error::limit("weekly limit", fl_base::error::LimitKind::Weekly, Some(5))
        .with_status(429)
        .with_data(serde_json::json!({ "plan": "pro" }));
    let limit = error
        .clone()
        .detail::<fl_base::error::Limit>()
        .copied()
        .unwrap();
    assert_eq!(
        (error.code, error.status(), limit.reset_at),
        (codes::PROVIDER_LIMIT, Some(429), Some(5))
    );
    assert_eq!(error.to_string(), "weekly limit");

    let missing = std::fs::read("/no/such/file").unwrap_err();
    let error = Error::file("read", "/no/such/file".as_ref(), missing);
    assert_eq!(error.code, codes::NOT_FOUND);
    assert!(error.message.starts_with("Cannot read /no/such/file: "));
    assert!(error.io_error().is_some());
}
