use std::time::Duration;

use fl_base::error::codes;
use fl_base::{Abort, Error, Result};
use fl_provider_wire::{ByteStream, Bytes, FailureKind, Origin, SseMessage, parse_sse};
use futures_util::{StreamExt, stream};
use tokio::time::{Instant, sleep};

use crate::support::{body, detail};

const IDLE: Duration = Duration::from_secs(60);

fn message(event: &str, data: &str) -> SseMessage {
    SseMessage {
        event: event.to_owned(),
        data: data.to_owned(),
    }
}

async fn read(body: ByteStream) -> Vec<SseMessage> {
    parse_sse(body, None, None)
        .map(|item| item.expect("an event"))
        .collect()
        .await
}

/// The pieces with a wait before each, and no end.
fn slowly(pieces: Vec<(u64, &'static str)>) -> ByteStream {
    stream::iter(pieces)
        .then(|(seconds, piece)| async move {
            sleep(Duration::from_secs(seconds)).await;
            Ok(Bytes::from_static(piece.as_bytes()))
        })
        .chain(stream::pending())
        .boxed()
}

#[tokio::test]
async fn events_do_not_depend_on_how_the_bytes_arrive() {
    let text = "\u{feff}event: first\ndata: {\"a\":1}\r\n\r\n: note\rdata:one\rdata:  two\r\r\
                id: 7\ndata\n\nevent: lost\n\ndata: При\u{1f642}вет\r\n\r\ndata: last";
    let expected = [
        message("first", "{\"a\":1}"),
        message("", "one\n two"),
        message("", "При\u{1f642}вет"),
        message("", "last"),
    ];
    assert_eq!(read(body(&[text])).await, expected);
    let bytes = text.as_bytes();
    for size in 1..=bytes.len() {
        let pieces: Vec<_> = bytes
            .chunks(size)
            .map(|piece| Ok(Bytes::copy_from_slice(piece)))
            .collect();
        assert_eq!(
            read(stream::iter(pieces).boxed()).await,
            expected,
            "pieces of {size}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn pings_and_empty_pieces_do_not_keep_an_answer_alive() {
    let still_waiting = [
        ": keepalive\n\n",
        "event: ping\ndata: {\"x\":1}\n\n",
        "data: {\"type\":\"ping\"}\n\n",
        "data: {\"choices\":[]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"\"},\"finish_reason\":null}]}\n\n",
    ];
    let pieces = still_waiting
        .iter()
        .cycle()
        .take(20)
        .map(|piece| (5, *piece))
        .collect();
    let started = Instant::now();
    let items: Vec<_> = parse_sse(slowly(pieces), None, Some(IDLE)).collect().await;
    assert_eq!(started.elapsed(), IDLE);
    let error = items.last().expect("an end").clone().expect_err("a stall");
    assert_eq!(error.message, "provider stream stalled after 60000ms");
    assert_eq!(detail(&error).origin, Origin::Stream(FailureKind::Timeout));
    assert!(error.retry().allowed);
    assert_eq!(items.iter().filter(|item| item.is_err()).count(), 1);
}

#[tokio::test(start_paused = true)]
async fn progress_starts_the_wait_again() {
    let progress = [
        "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"hm\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"choices\":[],\"usage\":{}}\n\n",
        "data: {\"type\":\"content_block_delta\"}\n\n",
        "data: [DONE]\n\n",
    ];
    let pieces: Vec<_> = progress.iter().map(|piece| (50, *piece)).collect();
    let events = parse_sse(slowly(pieces), None, Some(IDLE)).take(6);
    assert_eq!(
        events
            .filter(|item| std::future::ready(item.is_ok()))
            .count()
            .await,
        6
    );
}

#[tokio::test(start_paused = true)]
async fn the_time_of_a_slow_reader_does_not_count() {
    let pieces = vec![(1, "data: a\n\n"), (1, "data: b\n\n")];
    let mut events = parse_sse(slowly(pieces), None, Some(IDLE));
    assert!(events.next().await.expect("an event").is_ok());
    sleep(IDLE * 2).await;
    assert_eq!(
        events.next().await.expect("an event").expect("no stall"),
        message("", "b")
    );
}

#[tokio::test]
async fn a_stopped_stream_ends_without_half_an_event() {
    let signal = Abort::new();
    let pieces = body(&["data: one\n\ndata: two\n\ndata: thr"])
        .chain(stream::pending())
        .boxed();
    let mut events = parse_sse(pieces, Some(signal.clone()), None);
    assert_eq!(
        events.next().await.expect("an event").expect("one"),
        message("", "one")
    );
    signal.abort(Error::new(codes::TIMEOUT, "enough"));
    assert_eq!(
        events
            .next()
            .await
            .expect("an end")
            .expect_err("a stop")
            .message,
        "enough"
    );
    assert!(events.next().await.is_none());
}

#[tokio::test]
async fn an_emoji_that_is_cut_between_events_is_whole_again() {
    let events = [
        r#"{"i":0,"delta":"a\ud83d"}"#,
        r#"{"i":1}"#,
        r#"{"i":0,"delta":"\ude00b\ud83d"}"#,
        r#"{"i":0,"delta":"\ude80"}"#,
        r#"{"i":0,"delta":"C:\\ud83d"}"#,
    ];
    let text: String = events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    let read = read(body(&[&text])).await;
    let read: Vec<_> = read.iter().map(|message| message.data.as_str()).collect();
    let expected = [
        r#"{"i":0,"delta":"a"}"#,
        events[1],
        r#"{"i":0,"delta":"\ud83d\ude00b"}"#,
        r#"{"i":0,"delta":"\ud83d\ude80"}"#,
        events[4],
    ];
    assert_eq!(read, expected);
}

#[tokio::test]
async fn an_empty_piece_inside_a_line_end_changes_nothing() {
    let pieces = ["data: one\r", "", "\ndata: two\r\n\r", "", "\n"];
    assert_eq!(read(body(&pieces)).await, [message("", "one\ntwo")]);
}

#[tokio::test]
async fn an_error_of_the_body_is_passed_on() {
    let pieces: Vec<Result<Bytes>> = vec![
        Ok(Bytes::from_static(b"data: one\n\ndata: tw")),
        Err(Error::internal("lost")),
    ];
    let items: Vec<_> = parse_sse(stream::iter(pieces).boxed(), None, None)
        .collect()
        .await;
    assert_eq!(items.len(), 2);
    assert_eq!(items[1].clone().expect_err("an error").message, "lost");
}
