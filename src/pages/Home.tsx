import CodeEditor from "../components/Editor";
import Sidebar from "../components/Sidebar";
import Output from "../components/Output";
import { useCompilerRuntime } from "../hooks/useCompilerRuntime";
import type { LanguageId } from "../services/compilerManager";

const defaultLanguage: LanguageId = "python";

export default function Home() {
  const {
    language,
    setLanguage,
    code,
    setCode,
    output,
    status,
    installProgress,
    isRunning,
    isInstalling,
    isRemoving,
    runCurrentCode,
    installCurrentCompiler,
    removeCurrentCompiler,
  } = useCompilerRuntime(defaultLanguage);

  return (
    <div style={{ display: "flex", height: "100vh", background: "#111827", color: "#f8fafc" }}>
      <Sidebar
        language={language}
        setLanguage={setLanguage}
        status={status}
        progress={installProgress}
        installing={isInstalling}
        removing={isRemoving}
        disableLanguageSelect={isInstalling || isRemoving}
        onInstall={() => void installCurrentCompiler(false)}
        onReinstall={() => void installCurrentCompiler(true)}
        onRemove={() => void removeCurrentCompiler()}
      />

      <div style={{ flex: 1, display: "flex", flexDirection: "column", padding: "16px" }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "12px", marginBottom: "14px" }}>
          <button
            onClick={() => void runCurrentCode()}
            disabled={isRunning || isInstalling || isRemoving}
            style={{
              padding: "12px 22px",
              borderRadius: "8px",
              border: "none",
              background: isRunning ? "#374151" : "#2563eb",
              color: "white",
              cursor: isRunning || isInstalling || isRemoving ? "not-allowed" : "pointer",
              fontWeight: 600,
            }}
          >
            {isRunning ? "Running..." : "Run"}
          </button>

          <div style={{ color: "#cbd5e1", fontSize: "0.9rem" }}>
            {status?.managedInstalled
              ? `Using managed compiler ${status.version ? `(${status.version})` : ""}`
              : status?.availableInSystem
              ? `Using system compiler ${status.version ? `(${status.version})` : ""}`
              : status?.installSupported
              ? "No managed compiler installed yet."
              : "Compiler not available yet"}
          </div>
        </div>

        <div style={{ flex: 1, minHeight: 0, borderRadius: "16px", overflow: "hidden", boxShadow: "0 20px 60px rgba(0,0,0,0.35)" }}>
          <CodeEditor language={language} code={code} setCode={setCode} />
        </div>

        <Output output={output} />
      </div>
    </div>
  );
}
