use std::process::Command;
use std::sync::{Arc, Mutex};

use fl_base::testing::temp_dir;
use fl_tools_fs::{media_read_tool, read_tool};
use serde_json::json;

use crate::support::{context, run};

#[tokio::test]
async fn recording_and_fragment() {
    let dir = temp_dir();
    let file = dir.join("demo.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x120:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "4",
            "-threads",
            "1",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
        ])
        .arg(&file)
        .status();
    if matches!(&status,Err(error) if error.kind()==std::io::ErrorKind::NotFound) {
        return;
    }
    assert!(status.unwrap().success());
    let mut ctx = context(&dir);
    ctx.modalities = Some(Arc::new(vec!["image".into(), "audio".into()]));
    let parts = Arc::new(Mutex::new(Vec::new()));
    let saved = parts.clone();
    ctx.save_media = Some(Arc::new(move |media| {
        *saved.lock().unwrap() = media;
        Box::pin(async { Ok(Vec::new()) })
    }));
    let media = media_read_tool();
    let args = json!({"path":"demo.mp4"});
    let probe = run(&media, args.clone(), &ctx).await;
    assert!(probe.ok, "{:?}", probe.error);
    let data = probe.data.as_ref().unwrap();
    assert_eq!(probe.notice, None);
    assert_eq!(data["durationSeconds"], 4.);
    assert_eq!(data["width"], 160);
    assert_eq!(data["height"], 120);
    assert_eq!(data["sourceFps"], 30.);
    assert_eq!(data["hasAudio"], true);
    let fragment = run(
        &media,
        json!({"path":"demo.mp4","startSeconds":1,"endSeconds":3,"framesPerSecond":2}),
        &ctx,
    )
    .await;
    assert!(fragment.ok, "{:?}", fragment.error);
    assert_eq!(
        fragment.data.unwrap()["frameTimes"],
        json!([1., 1.5, 2., 2.5])
    );
    {
        let files = parts.lock().unwrap();
        assert_eq!(files.len(), 5);
        for (i, part) in files[..4].iter().enumerate() {
            assert_eq!(part.at_seconds, Some(1. + i as f64 / 2.));
            assert_eq!(part.media_type, "image/jpeg");
        }
        assert_eq!(files[4].media_type, "audio/wav");
        assert_eq!(files[4].at_seconds, Some(1.));
    }
    // A model without audio input is told so at once and gets only the pictures.
    let mut deaf = ctx.clone();
    deaf.modalities = Some(Arc::new(vec!["image".into()]));
    let told = run(&media, args.clone(), &deaf).await;
    assert!(told.notice.unwrap().contains("cannot hear it"));
    let range = json!({"path":"demo.mp4","startSeconds":1,"endSeconds":3});
    let seen = run(&media, range, &deaf).await;
    assert!(seen.notice.as_ref().unwrap().contains("cannot hear it"));
    assert_eq!(seen.data.unwrap()["methods"], json!(["frames", "unheard"]));
    let files = parts.lock().unwrap().clone();
    assert!(files.iter().all(|part| part.media_type == "image/jpeg"));
    // The sound goes on for two seconds after the last picture.
    let longer = dir.join("longer.mkv");
    let status = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(&file)
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=6"])
        .args(["-map", "0:v", "-map", "1:a", "-c:v", "copy"])
        .arg(&longer)
        .status();
    assert!(status.unwrap().success());
    for (start, frames) in [(3., json!([3., 3.5])), (4.5, json!([]))] {
        let args =
            json!({"path":"longer.mkv","startSeconds":start,"endSeconds":6,"framesPerSecond":2});
        let result = run(&media, args, &ctx).await;
        assert!(result.ok, "{:?}", result.error);
        assert_eq!(result.data.unwrap()["frameTimes"], frames);
    }
    let empty = run(&media, json!({"path":"demo.mp4","startSeconds":6}), &ctx).await;
    assert!(!empty.ok);
    assert_eq!(run(&read_tool(false), args, &ctx).await.data, probe.data);
}
