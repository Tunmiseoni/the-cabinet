import { open } from "@tauri-apps/plugin-dialog";
import type { Setting } from "../types";

export type Values = Record<string, unknown>;

export function SettingsFields({
  schema,
  values,
  onChange,
}: {
  schema: Setting[];
  values: Values;
  onChange: (values: Values) => void;
}) {
  const set = (key: string, value: unknown) =>
    onChange({ ...values, [key]: value });

  return (
    <div className="form">
      {schema.map((setting) => {
        const value = values[setting.key];
        const hint = setting.detect
          ? "Found by itself if left empty."
          : setting.required
            ? "Needed before you can play."
            : "Optional.";
        if (setting.type === "bool") {
          return (
            <label key={setting.key} className="field check">
              <input
                type="checkbox"
                checked={value === true}
                onChange={(event) => set(setting.key, event.target.checked)}
              />
              {setting.label}
            </label>
          );
        }
        if (setting.type === "choice") {
          return (
            <label key={setting.key} className="field">
              <span>{setting.label}</span>
              <select
                value={typeof value === "string" ? value : ""}
                onChange={(event) => set(setting.key, event.target.value)}
              >
                <option value="">—</option>
                {setting.options.map((option) => (
                  <option key={option} value={option}>
                    {option}
                  </option>
                ))}
              </select>
            </label>
          );
        }
        const browse =
          setting.type === "dir" || setting.type === "file"
            ? async () => {
                const picked = await open({
                  multiple: false,
                  directory: setting.type === "dir",
                });
                if (typeof picked === "string") set(setting.key, picked);
              }
            : null;
        return (
          <label key={setting.key} className="field">
            <span>{setting.label}</span>
            <div className="row2">
              <input
                type="text"
                value={typeof value === "string" ? value : ""}
                onChange={(event) => set(setting.key, event.target.value)}
              />
              {browse && (
                <button
                  type="button"
                  className="pill"
                  onClick={() => void browse()}
                >
                  Choose…
                </button>
              )}
            </div>
            {hint && <small>{hint}</small>}
          </label>
        );
      })}
    </div>
  );
}

export function cleaned(values: Values): Values {
  return Object.fromEntries(
    Object.entries(values).filter(
      ([, value]) => value !== "" && value !== undefined && value !== null,
    ),
  );
}
