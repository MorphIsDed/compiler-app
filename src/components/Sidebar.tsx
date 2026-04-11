import type { LanguageId } from "../services/compilerManager";

type Props = {
  language: LanguageId;
  setLanguage: (lang: LanguageId) => void;
  status?: {
    installed: boolean;
    installPending?: boolean;
    availableInSystem?: boolean;
    version?: string;
    path?: string;
  } | null;
  installing?: boolean;
  onInstall: () => void;
};

export default function Sidebar({ language, setLanguage, status, installing, onInstall }: Props) {
  return (
    <div style={{ width: "260px", padding: "18px", background: "#111827", display: "flex", flexDirection: "column", gap: "18px", borderRight: "1px solid #1f2937" }}>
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
        <div style={{ color: status?.installed ? "#86efac" : "#fca5a5", fontWeight: 600, marginBottom: "6px" }}>
          {status?.installed ? "Installed" : status?.installPending ? "Setup prepared" : "Not installed"}
        </div>
        <div style={{ color: "#cbd5e1", fontSize: "0.84rem" }}>
          {status?.installed
            ? status.version
              ? `Version ${status.version}`
              : status.availableInSystem
              ? "Available in system path"
              : "Installed locally"
            : status?.installPending
            ? "Install the language toolchain on your system, then retry."
            : "Click install to bootstrap a compiler"}
        </div>
      </div>

      <button
        onClick={onInstall}
        disabled={installing || status?.installed === true || status?.installPending === true}
        style={{
          padding: "12px 16px",
          borderRadius: "10px",
          border: "none",
          background: status?.installed || status?.installPending ? "#475569" : "#2563eb",
          color: "white",
          cursor: installing || status?.installed || status?.installPending ? "not-allowed" : "pointer",
        }}
      >
        {installing
          ? "Installing..."
          : status?.installed
          ? "Installed"
          : status?.installPending
          ? "Setup Prepared"
          : "Install Compiler"}
      </button>
    </div>
  );
}
