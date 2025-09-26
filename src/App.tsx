import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import "./App.css";

interface StreamInfo {
  port: number;
  status: string;
}

function App() {
  const [streamPort, setStreamPort] = useState<number | null>(null);
  const [streamStatus, setStreamStatus] = useState<string>("Initializing...");
  const [imageError, setImageError] = useState(false);

  useEffect(() => {
    // Listen for stream port
    const unlistenPort = listen<number>("stream-port", (event) => {
      console.log("Received stream port:", event.payload);
      setStreamPort(event.payload);
      setStreamStatus("Stream ready");
    });

    // Listen for stream status
    const unlistenStatus = listen<StreamInfo>("stream-status", (event) => {
      console.log("Stream status:", event.payload);
      setStreamStatus(event.payload.status);
    });

    // Get initial stream port
    invoke<number>("get_stream_port")
      .then((port) => {
        setStreamPort(port);
      })
      .catch((err) => {
        console.error("Failed to get stream port:", err);
      });

    // Cleanup
    return () => {
      unlistenPort.then((fn) => fn());
      unlistenStatus.then((fn) => fn());
    };
  }, []);

  const handleImageError = () => {
    setImageError(true);
    setStreamStatus("Failed to load stream");
  };

  const handleImageLoad = () => {
    setImageError(false);
    setStreamStatus("Stream playing");
  };

  const refreshStream = () => {
    setImageError(false);
    // Force refresh by changing key
    setStreamPort((prev) => (prev ? prev + 0.1 : prev));
  };

  return (
    <div className="app">
      <header className="app-header">
        <h1>RTSP Stream Viewer</h1>
        <div className="status-bar">
          <span className={`status-indicator ${streamStatus.includes("error") ? "error" : streamStatus.includes("playing") ? "active" : "loading"}`}></span>
          <span className="status-text">{streamStatus}</span>
        </div>
      </header>

      <main className="app-main">
        <div className="stream-container">
          {streamPort && !imageError ? (
            <img key={Math.floor(streamPort)} src={`http://127.0.0.1:${Math.floor(streamPort)}/video_feed`} alt="RTSP Stream" className="stream-video" onError={handleImageError} onLoad={handleImageLoad} />
          ) : (
            <div className="stream-placeholder">
              {imageError ? (
                <div className="error-message">
                  <p>Failed to load stream</p>
                  <button onClick={refreshStream}>Retry</button>
                </div>
              ) : (
                <div className="loading">
                  <div className="spinner"></div>
                  <p>{streamStatus}</p>
                </div>
              )}
            </div>
          )}
        </div>

        <div className="controls">
          <button onClick={refreshStream} disabled={!streamPort}>
            Refresh Stream
          </button>
          <div className="stream-info">
            <p>RTSP URL: rtsp://admin:admin@192.168.68.156:1935</p>
            {streamPort && <p>Stream Port: {Math.floor(streamPort)}</p>}
          </div>
        </div>
      </main>
    </div>
  );
}

export default App;
