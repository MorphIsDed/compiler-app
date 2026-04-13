import { Suspense, lazy, memo } from "react";

const MonacoEditor = lazy(() => import("@monaco-editor/react"));

type Props = {
  language: string;
  code: string;
  setCode: (value: string) => void;
};

function CodeEditor({ language, code, setCode }: Props) {
  return (
    <Suspense
      fallback={
        <div style={{ display: "grid", placeItems: "center", height: "100%", background: "#020617", color: "#94a3b8" }}>
          Loading editor...
        </div>
      }
    >
      <MonacoEditor
        height="100%"
        language={language}
        value={code}
        theme="vs-dark"
        onChange={(value) => setCode(value || "")}
      />
    </Suspense>
  );
}

export default memo(CodeEditor);
