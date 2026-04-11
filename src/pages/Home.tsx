import { useCallback, useEffect, useMemo, useState } from "react";
import {
  getCompilerStatus,
  installCompiler,
  runCode,
  supportedLanguages,
  type CompilerStatus,
  type LanguageId,
} from "../services/compilerManager";

import CodeEditor from "../components/Editor";
import Sidebar from "../components/Sidebar";
import Output from "../components/Output";

const defaultLanguage: LanguageId = "python";

export default function Home() {
  const [language, setLanguage] = useState<LanguageId>(defaultLanguage);
  const [code, setCode] = useState(() => {
    const defaultLaunch = supportedLanguages.find((item) => item.id === defaultLanguage);
    return defaultLaunch?.example ?? "";
  });
  const [output, setOutput] = useState("");
  const [status, setStatus] = useState<CompilerStatus | null>(null);
  const [isRunning, setIsRunning] = useState(false);
  const [isInstalling, setIsInstalling] = useState(false);

  const currentLanguage = useMemo(
    () => supportedLanguages.find((item) => item.id === language) ?? supportedLanguages[0],
    [language]
  );

  const loadCompilerStatus = useCallback(async () => {
    try {
      const compilerStatus = await getCompilerStatus(language);
      setStatus(compilerStatus);
    } catch (error) {
      setStatus({
        language,
        installed: false,
        installPending: false,
        availableInSystem: false,
      });
      setOutput(typeof error === "string" ? error : "Failed to retrieve compiler status.");
    }
  }, [language]);

  useEffect(() => {
    loadCompilerStatus();
  }, [loadCompilerStatus]);

  useEffect(() => {
    const defaultCode = currentLanguage.example;
    setCode((current) => (current.trim().length === 0 ? defaultCode : current));
  }, [currentLanguage]);

  const handleRun = async () => {
    setIsRunning(true);
    setOutput("Running...");

    try {
      const result = await runCode(language, code);
      setOutput(result);
    } catch (error) {
      setOutput(typeof error === "string" ? error : "Execution failed.");
    } finally {
      setIsRunning(false);
    }
  };

  const handleInstall = async () => {
    setIsInstalling(true);
    setOutput("Installing compiler...");

    try {
      const result = await installCompiler(language);
      await loadCompilerStatus();
      setOutput(result);
    } catch (error) {
      setOutput(typeof error === "string" ? error : "Compiler install failed.");
    } finally {
      setIsInstalling(false);
    }
  };

  return (
    <div style={{ display: "flex", height: "100vh", background: "#111827", color: "#f8fafc" }}>
      <Sidebar
        language={language}
        setLanguage={setLanguage}
        status={status}
        onInstall={handleInstall}
        installing={isInstalling}
      />

      <div style={{ flex: 1, display: "flex", flexDirection: "column", padding: "16px" }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "12px", marginBottom: "14px" }}>
          <button
            onClick={handleRun}
            disabled={isRunning}
            style={{
              padding: "12px 22px",
              borderRadius: "8px",
              border: "none",
              background: isRunning ? "#374151" : "#2563eb",
              color: "white",
              cursor: isRunning ? "not-allowed" : "pointer",
              fontWeight: 600,
            }}
          >
            {isRunning ? "Running..." : "Run"}
          </button>

          <div style={{ color: "#cbd5e1", fontSize: "0.9rem" }}>
            {status?.installed
              ? `Compiler available ${status.version ? `(${status.version})` : ""}`
              : status?.installPending
              ? "Compiler setup prepared. Install the toolchain on your system to enable execution."
              : "Compiler not installed locally"}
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
