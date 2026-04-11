import Editor from "@monaco-editor/react";

type Props = {
  language: string;
  code: string;
  setCode: (value: string) => void;
};

export default function CodeEditor({ language, code, setCode }: Props) {
  return (
    <Editor
      height="100%"
      language={language}
      value={code}
      theme="vs-dark"
      onChange={(value) => setCode(value || "")}
    />
  );
}