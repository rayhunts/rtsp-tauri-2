// Prevents additional console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use axum::{
    body::Body,
    extract::State,
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};
// use tauri::Manager;
use tauri::Emitter;
type FrameSender = mpsc::Sender<Vec<u8>>;
type FrameReceiver = Arc<Mutex<mpsc::Receiver<Vec<u8>>>>;
#[derive(Clone, serde::Serialize)]
struct StreamInfo {
    port: u16,
    status: String,
}
/// Sets up and runs the GStreamer pipeline.
fn run_gstreamer_pipeline(tx: FrameSender, app_handle: tauri::AppHandle) -> Result<(), anyhow::Error> {
    gst::init()?;
    // Your RTSP URL
    let rtsp_url = "rtsp://admin:admin@192.168.68.110:1935";
    // Complete GStreamer pipeline string
    let pipeline_str = format!(
        "rtspsrc location={} latency=0 ! rtph264depay ! h264parse ! decodebin ! videoconvert ! jpegenc ! appsink name=sink",
        rtsp_url
    );
    println!("Starting GStreamer pipeline: {}", pipeline_str);
    // Emit status to frontend
    let _ = app_handle.emit("stream-status", StreamInfo {
        port: 0,
        status: "connecting".to_string(),
    });
    let pipeline = gst::parse::launch(&pipeline_str)?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow::anyhow!("Failed to downcast to Pipeline"))?;
    let appsink = pipeline
        .by_name("sink")
        .ok_or_else(|| anyhow::anyhow!("Failed to find appsink"))?
        .downcast::<gst_app::AppSink>()
        .map_err(|_| anyhow::anyhow!("Failed to downcast to AppSink"))?;
    // Set up a callback to receive buffers from the appsink
    appsink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                let frame_data = map.as_slice().to_vec();
                // Send the JPEG frame to our Axum handler
                let _ = tx.blocking_send(frame_data);
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    pipeline.set_state(gst::State::Playing)?;
    println!("Pipeline is now playing");
    let _ = app_handle.emit("stream-status", StreamInfo {
        port: 0,
        status: "playing".to_string(),
    });
    // Let the main thread run GStreamer's event loop
    let bus = pipeline.bus().unwrap();
    for msg in bus.iter_timed(gst::ClockTime::NONE) {
        use gst::MessageView;
        match msg.view() {
            MessageView::Eos(..) => break,
            MessageView::Error(err) => {
                eprintln!(
                    "Error from {:?}: {} ({:?})",
                    err.src().map(|s| s.path_string()),
                    err.error(),
                    err.debug()
                );
                let _ = app_handle.emit("stream-status", StreamInfo {
                    port: 0,
                    status: format!("error: {}", err.error()),
                });
                break;
            }
            MessageView::StateChanged(state_changed) => {
                if state_changed.src().map(|s| s == &pipeline).unwrap_or(false) {
                    println!(
                        "Pipeline state changed from {:?} to {:?}",
                        state_changed.old(),
                        state_changed.current()
                    );
                }
            }
            _ => (),
        }
    }
    pipeline.set_state(gst::State::Null)?;
    Ok(())
}
/// The Axum handler that streams the MJPEG video.
async fn video_feed_handler(State(rx): State<FrameReceiver>) -> impl IntoResponse {
    let stream = async_stream::stream! {
        let mut rx_lock = rx.lock().await;
        while let Some(frame) = rx_lock.recv().await {
            let frame_bytes = [
                "--frame\r\n".as_bytes(),
                "Content-Type: image/jpeg\r\n".as_bytes(),
                "Content-Length: ".as_bytes(),
                frame.len().to_string().as_bytes(),
                "\r\n\r\n".as_bytes(),
                &frame,
                "\r\n".as_bytes(),
            ].concat();
            yield Ok::<_, axum::Error>(frame_bytes);
        }
    };
    Response::builder()
        .header("Content-Type", "multipart/x-mixed-replace; boundary=frame")
        .header("Cache-Control", "no-cache, private")
        .header("Pragma", "no-cache")
        .header("Connection", "keep-alive")
        .body(Body::from_stream(stream))
        .unwrap()
}
async fn start_streaming_server(app_handle: tauri::AppHandle) -> Result<u16, Box<dyn std::error::Error>> {
    // Channel to send frames from GStreamer to Axum
    let (tx, rx) = mpsc::channel::<Vec<u8>>(10);
    let shared_rx = Arc::new(Mutex::new(rx));
    // Spawn a separate thread for the blocking GStreamer pipeline
    std::thread::spawn({
        let app_handle = app_handle.clone();
        move || {
            if let Err(e) = run_gstreamer_pipeline(tx, app_handle) {
                eprintln!("GStreamer pipeline error: {}", e);
            }
        }
    });
    // Bind to port 2000 (or 0 for random)
    let addr = SocketAddr::from(([127, 0, 0, 1], 2000));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    // Get the actual port that was assigned
    let actual_addr = listener.local_addr()?;
    let port = actual_addr.port();
    // Set up the Axum router
    let app = Router::new()
        .route("/video_feed", get(video_feed_handler))
        .with_state(shared_rx);
    println!("Streaming server listening on port {}", port);
    // Emit the port to the frontend
    let _ = app_handle.emit("stream-port", port);
    // Spawn the server in the background
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Ok(port)
}
#[tauri::command]
async fn get_stream_port() -> Result<u16, String> {
    Ok(2000)
}
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let app_handle = app.handle().clone();
            // Start the streaming server when the app starts
            tauri::async_runtime::spawn(async move {
                match start_streaming_server(app_handle).await {
                    Ok(port) => println!("Streaming server started on port {}", port),
                    Err(e) => eprintln!("Failed to start streaming server: {}", e),
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_stream_port])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
pub fn rtsp_server() {
    run();
}






