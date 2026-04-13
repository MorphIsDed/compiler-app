import { invoke } from "@tauri-apps/api/core";

export type LanguageId = "python" | "cpp" | "java";

export type CompilerStatus = {
  language: LanguageId;
  installed: boolean;
  managedInstalled: boolean;
  availableInSystem: boolean;
  installSupported: boolean;
  activeSource: "managed" | "system" | "unavailable";
  path?: string;
  version?: string;
};

export type InstallProgress = {
  language: LanguageId;
  stage: string;
  progress: number;
  message: string;
  indeterminate: boolean;
};

export const supportedLanguages: Array<{
  id: LanguageId;
  label: string;
  example: string;
}> = [
  {
    id: "python",
    label: "Python",
    example: 'print("Hello from Python")',
  },
  {
    id: "cpp",
    label: "C++",
    example: '#include <iostream>\nint main() { std::cout << "Hello from C++"; return 0; }',
  },
  {
    id: "java",
    label: "Java",
    example: 'public class Main {\n  public static void main(String[] args) {\n    System.out.println("Hello from Java");\n  }\n}',
  },
];

export async function getCompilerStatus(language: LanguageId): Promise<CompilerStatus> {
  return (await invoke("get_compiler_status", { language })) as CompilerStatus;
}

export async function installCompiler(language: LanguageId, reinstall = false): Promise<string> {
  return (await invoke("install_compiler", { language, reinstall })) as string;
}

export async function removeCompiler(language: LanguageId): Promise<string> {
  return (await invoke("remove_compiler", { language })) as string;
}

export async function runCode(language: LanguageId, code: string): Promise<string> {
  return (await invoke("run_code", { language, code })) as string;
}
