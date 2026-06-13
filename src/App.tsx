import { useCallback, useEffect, useState } from "react";
import {
  type CorePhase,
  type CoreStatus,
  getCoreStatus,
  simulateCoreTransition,
} from "./core";

const phaseLabels: Record<CorePhase, string> = {
  stopped: "已停止",
  starting: "启动中",
  running: "运行中",
  stopping: "停止中",
  error: "错误",
};

const initialStatus: CoreStatus = {
  phase: "stopped",
  last_error: null,
  restart_attempts: 0,
};

export function App() {
  const [status, setStatus] = useState(initialStatus);
  const [message, setMessage] = useState("正在读取 Rust 核心状态...");

  const refresh = useCallback(async () => {
    try {
      setStatus(await getCoreStatus());
      setMessage("Tauri 命令通道正常");
    } catch (error) {
      setMessage(`当前运行在浏览器模式：${String(error)}`);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  async function transition(target: CorePhase) {
    try {
      setStatus(await simulateCoreTransition(target));
      setMessage(`状态已切换为：${phaseLabels[target]}`);
    } catch (error) {
      setMessage(String(error));
    }
  }

  return (
    <main className="shell">
      <section className="hero">
        <p className="eyebrow">CLASHZ / STAGE 0</p>
        <h1>技术验证控制台</h1>
        <p className="description">
          当前构建验证 Tauri 命令通道与核心生命周期状态机。真实 mihomo
          Sidecar 将在下一验证关卡接入。
        </p>
      </section>

      <section className="status-card">
        <div>
          <span className={`status-dot status-${status.phase}`} />
          <span className="status-label">核心状态</span>
        </div>
        <strong>{phaseLabels[status.phase]}</strong>
        <dl>
          <div>
            <dt>恢复次数</dt>
            <dd>{status.restart_attempts}</dd>
          </div>
          <div>
            <dt>最近错误</dt>
            <dd>{status.last_error ?? "无"}</dd>
          </div>
        </dl>
      </section>

      <section className="controls" aria-label="状态机验证操作">
        <button onClick={() => void transition("starting")}>模拟启动</button>
        <button onClick={() => void transition("running")}>标记运行</button>
        <button onClick={() => void transition("stopping")}>模拟停止</button>
        <button onClick={() => void transition("stopped")}>标记停止</button>
        <button
          className="danger"
          onClick={() => void transition("error")}
        >
          模拟错误
        </button>
      </section>

      <p className="message">{message}</p>
    </main>
  );
}

