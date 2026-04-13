import type { CompilerStatus, LanguageId } from "../services/compilerManager";

type Props = {
  language: LanguageId;
  setLanguage: (lang: LanguageId) => void;
  status?: CompilerStatus | null;
  installing?: boolean;
  removing?: boolean;
  onInstall: () => void;
  onReinstall: () => void;
  onRemove: () => void;
};

function formatLanguageLabel(language: LanguageId) {
  return language === "cpp" ? "C++" : language[0].toUpperCase() + language.slice(1);
}

function getStatusTone(status?: CompilerStatus | null) {
  if (status?.managedInstalled || status?.availableInSystem) {
    return "#86efac";
  }

  return "#fca5a5";
}

function getStatusLabel(status?: CompilerStatus | null) {
  if (status?.managedInstalled) {
    return "Installed internally";
  }

  if (status?.availableInSystem) {
    return "Available on system";
  }

  return "Not installed";
}

export default function Sidebar({
  language,
  setLanguage,
  status,
  installing,
  removing,
  onInstall,
  onReinstall,
  onRemove,
}: Props) {
  const canInstall = Boolean(status?.installSupported) && !status?.managedInstalled;
  const canReinstall = Boolean(status?.installSupported) && Boolean(status?.managedInstalled);
  const canRemove = Boolean(status?.managedInstalled);

  return (
    <div style={{ width: "280px", padding: "18px", background: "#111827", display: "flex", flexDirection: "column", gap: "18px", borderRight: "1px solid #1f2937" }}>
      <div>
        <h3 style={{ color: "#e2e8f0", marginBottom: "8px" }}>Languages</h3>
        <select
          value={language}
          onChange={(e) => setLanguage(e.target.value as LanguageId)}
          style={{ width: "100%", padding: "10px", borderRadius: "10px", border: "1px solid #374151", background: "#0f172a", color: "#f8fafc" }}
        >
          <option value="python">Python</option>
          <option value="cpp">C++</option>
          <option value="java">Java</option>
        </select>
      </div>

      <div style={{ padding: "14px", borderRadius: "14px", background: "#1e293b" }}>
        <div style={{ color: "#94a3b8", fontSize: "0.86rem", marginBottom: "8px" }}>Compiler status</div>
        <div style={{ color: getStatusTone(status), fontWeight: 600, marginBottom: "6px" }}>
          {getStatusLabel(status)}
        </div>
        <div style={{ color: "#cbd5e1", fontSize: "0.84rem" }}>
          {status?.managedInstalled
            ? status.version
              ? `Managed runtime ready: ${status.version}`
              : "Managed compiler ready for zero-setup execution"
            : status?.availableInSystem
            ? status.version
              ? `System toolchain detected: ${status.version}`
              : "System toolchain detected and ready"
            : status?.installSupported
            ? "Install a managed compiler into the app storage"
            : "Managed installation is not available yet for this language"}
        </div>
        {status?.path ? (
          <div style={{ marginTop: "8px", color: "#94a3b8", fontSize: "0.76rem", wordBreak: "break-all" }}>
            {status.path}
          </div>
        ) : null}
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
        <button
          onClick={onInstall}
          disabled={installing || removing || !canInstall}
          style={{
            padding: "12px 16px",
            borderRadius: "10px",
            border: "none",
            background: canInstall ? "#2563eb" : "#475569",
            color: "white",
            cursor: installing || removing || !canInstall ? "not-allowed" : "pointer",
          }}
        >
          {installing && canInstall ? "Installing..." : `Install ${formatLanguageLabel(language)}`}
        </button>

        <button
          onClick={onReinstall}
          disabled={installing || removing || !canReinstall}
          style={{
            padding: "12px 16px",
            borderRadius: "10px",
            border: "1px solid #334155",
            background: canReinstall ? "#0f172a" : "#1e293b",
            color: "#e2e8f0",
            cursor: installing || removing || !canReinstall ? "not-allowed" : "pointer",
          }}
        >
          {installing && canReinstall ? "Reinstalling..." : "Reinstall"}
        </button>

        <button
          onClick={onRemove}
          disabled={installing || removing || !canRemove}
          style={{
            padding: "12px 16px",
            borderRadius: "10px",
            border: "1px solid #7f1d1d",
            background: canRemove ? "#450a0a" : "#1e293b",
            color: "#fecaca",
            cursor: installing || removing || !canRemove ? "not-allowed" : "pointer",
          }}
        >
          {removing ? "Removing..." : "Remove"}
        </button>
      </div>
    </div>
  );
}
