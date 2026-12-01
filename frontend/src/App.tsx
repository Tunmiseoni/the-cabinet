import { useEffect, useState } from "react";
import { Cabinet } from "@/cabinet/Cabinet";
import { SettingsDialog } from "@/components/SettingsDialog";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { getConfig, setConfig as saveConfig } from "@/lib/api";
import { useInvoke } from "@/lib/query";
import { useUpdater } from "@/lib/updater";
import type { Config } from "@/lib/types";

function App() {
  const [settingsOpen, setSettingsOpen] = useState(false);
  const updater = useUpdater();
  const configQuery = useInvoke("config", getConfig);

  useEffect(() => {
    document.documentElement.classList.add("dark");
  }, []);

  const handleSaveConfig = async (next: Config) => {
    configQuery.mutate(await saveConfig(next));
  };

  return (
    <TooltipProvider>
      <Cabinet updater={updater} onSettings={() => setSettingsOpen(true)} />
      <SettingsDialog
        open={settingsOpen}
        onOpenChange={setSettingsOpen}
        config={configQuery.data}
        onSave={handleSaveConfig}
        updater={updater}
      />
      <Toaster position="bottom-right" />
    </TooltipProvider>
  );
}

export default App;
