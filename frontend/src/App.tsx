import { useEffect, useState } from "react";
import { Cabinet } from "@/cabinet/Cabinet";
import { LegacyApp } from "@/components/LegacyApp";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useUpdater } from "@/lib/updater";

function App() {
  const [legacy, setLegacy] = useState(false);
  const updater = useUpdater();

  useEffect(() => {
    document.documentElement.classList.add("dark");
  }, []);

  if (legacy) return <LegacyApp onClose={() => setLegacy(false)} />;

  return (
    <TooltipProvider>
      <Cabinet updater={updater} onLegacy={() => setLegacy(true)} />
    </TooltipProvider>
  );
}

export default App;
