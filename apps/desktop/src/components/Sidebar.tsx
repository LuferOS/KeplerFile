import {
  FlaskConical,
  FolderCog,
  History,
  LayoutDashboard,
  ListFilter,
  PanelLeftClose,
  PanelLeftOpen,
  Pause,
  Play,
  Settings,
} from "lucide-react";
import type { NavTab, OrganizationMode } from "../types/ipc";
import { APP_VERSION, translateOrganizationMode } from "../utils/format";

interface SidebarProps {
  activeTab: NavTab;
  collapsed: boolean;
  globalPaused: boolean;
  busyPause: boolean;
  organizationMode: OrganizationMode;
  schemaVersion: number;
  onSelectTab: (tab: NavTab) => void;
  onToggleCollapsed: () => void;
  onTogglePause: () => void;
}

const NAV_ITEMS: Array<{
  id: NavTab;
  label: string;
  icon: typeof LayoutDashboard;
}> = [
  { id: "dashboard", label: "Panel", icon: LayoutDashboard },
  { id: "folders", label: "Carpetas vigiladas", icon: FolderCog },
  { id: "rules", label: "Reglas", icon: ListFilter },
  { id: "simulator", label: "Simulador", icon: FlaskConical },
  { id: "history", label: "Historial", icon: History },
  { id: "settings", label: "Ajustes", icon: Settings },
];

export function Sidebar({
  activeTab,
  collapsed,
  globalPaused,
  busyPause,
  organizationMode,
  schemaVersion,
  onSelectTab,
  onToggleCollapsed,
  onTogglePause,
}: SidebarProps) {
  return (
    <aside
      className={`flex flex-col border-r border-slate-200/90 dark:border-zinc-800/90 bg-white/75 dark:bg-zinc-900/85 backdrop-blur-md select-none transition-all duration-200 ${
        collapsed ? "w-16" : "w-64"
      }`}
    >
      <div className="flex items-center justify-between px-3 py-3.5 border-b border-slate-200/80 dark:border-zinc-800">
        {!collapsed ? (
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="h-8 w-8 rounded-lg bg-gradient-to-br from-sky-600 to-blue-700 text-white flex items-center justify-center text-xs font-bold shadow-xs shrink-0">
              KF
            </div>
            <div className="min-w-0">
              <p className="text-sm font-semibold text-slate-900 dark:text-zinc-100 truncate">
                KeplerFile
              </p>
              <p className="text-[11px] text-slate-500 dark:text-zinc-400 truncate">
                Organización local inteligente
              </p>
            </div>
          </div>
        ) : (
          <div className="h-8 w-8 mx-auto rounded-lg bg-gradient-to-br from-sky-600 to-blue-700 text-white flex items-center justify-center text-xs font-bold shadow-xs">
            KF
          </div>
        )}
        {!collapsed ? (
          <button
            type="button"
            onClick={onToggleCollapsed}
            title="Contraer barra lateral"
            className="rounded-lg p-1.5 text-slate-500 hover:text-slate-900 dark:text-zinc-400 dark:hover:text-zinc-100 hover:bg-slate-200/70 dark:hover:bg-zinc-800 transition-colors"
          >
            <PanelLeftClose className="h-4 w-4" />
          </button>
        ) : null}
      </div>

      {collapsed ? (
        <div className="flex justify-center py-2 border-b border-slate-200/80 dark:border-zinc-800">
          <button
            type="button"
            onClick={onToggleCollapsed}
            title="Expandir barra lateral"
            className="rounded-lg p-1.5 text-slate-500 hover:text-slate-900 dark:text-zinc-400 dark:hover:text-zinc-100 hover:bg-slate-200/70 dark:hover:bg-zinc-800 transition-colors"
          >
            <PanelLeftOpen className="h-4 w-4" />
          </button>
        </div>
      ) : null}

      <div className="px-2.5 pt-3 pb-2">
        <div
          className={`rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-slate-50/90 dark:bg-zinc-950/70 p-2.5 shadow-2xs ${
            collapsed ? "flex flex-col items-center gap-2" : ""
          }`}
        >
          <div className="flex items-center gap-2">
            <span
              className={`h-2.5 w-2.5 rounded-full shrink-0 ${
                globalPaused
                  ? "bg-amber-500 shadow-[0_0_0_3px_rgba(245,158,11,0.18)]"
                  : "bg-emerald-500 shadow-[0_0_0_3px_rgba(16,185,129,0.18)]"
              }`}
            />
            {!collapsed ? (
              <div className="min-w-0">
                <p className="text-xs font-semibold text-slate-800 dark:text-zinc-200 truncate">
                  {globalPaused ? "Motor en pausa" : "Motor activo"}
                </p>
                <p className="text-[11px] text-slate-500 dark:text-zinc-400 truncate">
                  {translateOrganizationMode(organizationMode)}
                </p>
              </div>
            ) : null}
          </div>

          <button
            type="button"
            disabled={busyPause}
            onClick={onTogglePause}
            title={globalPaused ? "Reanudar vigilancia" : "Pausar vigilancia"}
            className={`mt-2.5 w-full inline-flex items-center justify-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors disabled:opacity-50 ${
              globalPaused
                ? "border-sky-200 bg-sky-50 text-sky-700 hover:bg-sky-100 dark:border-sky-900 dark:bg-sky-950/60 dark:text-sky-300 dark:hover:bg-sky-900/60"
                : "border-slate-200 bg-white text-slate-700 hover:bg-slate-100 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-200 dark:hover:bg-zinc-700"
            }`}
          >
            {globalPaused ? (
              <Play className="h-3.5 w-3.5" />
            ) : (
              <Pause className="h-3.5 w-3.5" />
            )}
            {!collapsed ? (
              <span>{globalPaused ? "Reanudar" : "Pausar"}</span>
            ) : null}
          </button>
        </div>
      </div>

      <nav className="flex-1 px-2.5 py-2 space-y-1 overflow-y-auto">
        {NAV_ITEMS.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelectTab(item.id)}
              title={collapsed ? item.label : undefined}
              className={`relative w-full flex items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition-all ${
                active
                  ? "bg-white dark:bg-zinc-800/90 text-sky-700 dark:text-sky-300 shadow-xs border border-slate-200/90 dark:border-zinc-700"
                  : "text-slate-600 dark:text-zinc-400 hover:bg-slate-200/50 dark:hover:bg-zinc-800/60 hover:text-slate-900 dark:hover:text-zinc-100 border border-transparent"
              } ${collapsed ? "justify-center px-0" : ""}`}
            >
              {active && !collapsed ? (
                <span className="absolute left-0 top-2 bottom-2 w-0.5 rounded-full bg-sky-600 dark:bg-sky-400" />
              ) : null}
              <Icon className="h-4 w-4 shrink-0" />
              {!collapsed ? <span className="truncate">{item.label}</span> : null}
            </button>
          );
        })}
      </nav>

      {!collapsed ? (
        <div className="px-4 py-3 border-t border-slate-200/80 dark:border-zinc-800 flex items-center justify-between text-[11px] text-slate-500 dark:text-zinc-500">
          <span>KeplerFile v{APP_VERSION}</span>
          <span className="font-mono">Esquema {schemaVersion}</span>
        </div>
      ) : null}
    </aside>
  );
}
