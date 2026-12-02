import { useEffect } from "react";
import { Cabinet } from "@/cabinet/Cabinet";
import { useUpdater } from "@/lib/updater";

function App() {
  const updater = useUpdater();

  useEffect(() => {
    document.documentElement.classList.add("dark");
  }, []);

  return <Cabinet updater={updater} />;
}

export default App;
