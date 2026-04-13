import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useState } from "react";
import {
  getCompilerStatus,
  installCompiler,
  removeCompiler,
  runCode,
  supportedLanguages,
  type CompilerStatus,
  type InstallProgress,
  type LanguageId,
} from "../services/compilerManager";

const INSTALL_PROGRESS_EVENT = "compiler-install-progress";

export function useCompilerRuntime(defaultLanguage: LanguageId) {
  const [language, setLanguage] = useState<LanguageId>(defaultLanguage);
  const [code, setCode] = useState(() => {
    const initialLanguage = supportedLanguages.find((item) => item.id === defaultLanguage);
    return initialLanguage?.example ?? "";
  });
  const [output, setOutput] = useState("");
  const [status, setStatus] = useState<CompilerStatus | null>(null);
  const [installProgress, setInstallProgress] = useState<InstallProgress | null>(null);
  const [isRunning, setIsRunning] = useState(false);
  const [isInstalling, setIsInstalling] = useState(false);
  const [isRemoving, setIsRemoving] = useState(false);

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
        managedInstalled: false,
        availableInSystem: false,
        installSupported: false,
        activeSource: "unavailable",
      });
      setOutput(typeof error === "string" ? error : "Failed to retrieve compiler status.");
    }
  }, [language]);

  useEffect(() => {
    void loadCompilerStatus();
  }, [loadCompilerStatus]);

  useEffect(() => {
    const defaultCode = currentLanguage.example;
    setCode((current) => (current.trim().length === 0 ? defaultCode : current));
  }, [currentLanguage]);

  useEffect(() => {
    setInstallProgress((current) => {
      if (!current) {
        return current;
      }

      return current.language === language ? current : null;
    });
  }, [language]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;

    const setupListener = async () => {
      const detach = await listen<InstallProgress>(INSTALL_PROGRESS_EVENT, (event) => {
        setInstallProgress(event.payload);
      });

      if (disposed) {
        await detach();
        return;
      }

      unlisten = detach;
    };

    void setupListener();

    return () => {
      disposed = true;
      void unlisten?.();
    };
  }, []);

  const runCurrentCode = useCallback(async () => {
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
  }, [code, language]);

  const installCurrentCompiler = useCallback(
    async (reinstall = false) => {
      setIsInstalling(true);
      setInstallProgress({
        language,
        stage: "preparing",
        progress: 0,
        message: reinstall ? "Preparing reinstall..." : "Preparing installation...",
        indeterminate: false,
      });
      setOutput(reinstall ? "Reinstalling compiler..." : "Installing compiler...");

      try {
        const result = await installCompiler(language, reinstall);
        await loadCompilerStatus();
        setOutput(result);
      } catch (error) {
        setOutput(typeof error === "string" ? error : "Compiler install failed.");
      } finally {
        setIsInstalling(false);
      }
    },
    [language, loadCompilerStatus]
  );

  const removeCurrentCompiler = useCallback(async () => {
    setIsRemoving(true);
    setOutput("Removing compiler...");

    try {
      const result = await removeCompiler(language);
      await loadCompilerStatus();
      setInstallProgress(null);
      setOutput(result);
    } catch (error) {
      setOutput(typeof error === "string" ? error : "Compiler removal failed.");
    } finally {
      setIsRemoving(false);
    }
  }, [language, loadCompilerStatus]);

  return {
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
    currentLanguage,
    loadCompilerStatus,
    runCurrentCode,
    installCurrentCompiler,
    removeCurrentCompiler,
  };
}
