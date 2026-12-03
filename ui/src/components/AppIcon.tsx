import {
  Box,
  Code2,
  Database,
  Feather,
  FileText,
  FolderOpen,
  GitBranch,
  Globe,
  HeartPulse,
  Lock,
  Server,
  StickyNote,
  Table2,
  TrendingUp,
  Workflow,
  Zap,
} from "lucide-preact";
import type { AppCategory } from "../api";

interface Props {
  id: string;
  category?: AppCategory;
  size?: "sm" | "md" | "lg";
}

export function AppIcon({ id, category, size = "md" }: Props) {
  const sizeCls =
    size === "sm"
      ? "h-8 w-8 rounded-lg"
      : size === "lg"
        ? "h-11 w-11 rounded-xl"
        : "h-10 w-10 rounded-xl";
  const iconSize = size === "sm" ? 15 : size === "lg" ? 21 : 18;

  const entry = (() => {
    switch (id) {
      case "wordpress":
        return { Icon: Globe, cls: "bg-sky-500/15 text-sky-400 border-sky-500/30" };
      case "ghost":
        return { Icon: Feather, cls: "bg-violet-500/15 text-violet-400 border-violet-500/30" };
      case "php-site":
        return { Icon: Code2, cls: "bg-indigo-500/15 text-indigo-400 border-indigo-500/30" };
      case "nginx":
        return { Icon: Server, cls: "bg-emerald-500/15 text-emerald-400 border-emerald-500/30" };
      case "n8n":
        return { Icon: Zap, cls: "bg-amber-500/15 text-amber-400 border-amber-500/30" };
      case "node-red":
        return { Icon: Workflow, cls: "bg-rose-500/15 text-rose-400 border-rose-500/30" };
      case "nocodb":
        return { Icon: Table2, cls: "bg-teal-500/15 text-teal-400 border-teal-500/30" };
      case "uptime-kuma":
        return { Icon: HeartPulse, cls: "bg-emerald-500/15 text-emerald-400 border-emerald-500/30" };
      case "vaultwarden":
        return { Icon: Lock, cls: "bg-sky-500/15 text-sky-400 border-sky-500/30" };
      case "umami":
        return { Icon: TrendingUp, cls: "bg-violet-500/15 text-violet-400 border-violet-500/30" };
      case "stirling-pdf":
        return { Icon: FileText, cls: "bg-rose-500/15 text-rose-400 border-rose-500/30" };
      case "filebrowser":
        return { Icon: FolderOpen, cls: "bg-amber-500/15 text-amber-400 border-amber-500/30" };
      case "memos":
        return { Icon: StickyNote, cls: "bg-teal-500/15 text-teal-400 border-teal-500/30" };
      case "gitea":
        return { Icon: GitBranch, cls: "bg-emerald-500/15 text-emerald-400 border-emerald-500/30" };
      case "postgres":
        return { Icon: Database, cls: "bg-sky-500/15 text-sky-400 border-sky-500/30" };
      case "mariadb":
        return { Icon: Database, cls: "bg-cyan-500/15 text-cyan-400 border-cyan-500/30" };
      case "mongodb":
        return { Icon: Database, cls: "bg-emerald-500/15 text-emerald-400 border-emerald-500/30" };
      case "redis":
        return { Icon: Database, cls: "bg-rose-500/15 text-rose-400 border-rose-500/30" };
      default:
        return category === "database"
          ? { Icon: Database, cls: "bg-sky-500/15 text-sky-400 border-sky-500/30" }
          : { Icon: Box, cls: "bg-emerald-500/15 text-emerald-400 border-emerald-500/30" };
    }
  })();

  const Icon = entry.Icon;
  return (
    <div class={`${sizeCls} border flex items-center justify-center shrink-0 ${entry.cls}`}>
      <Icon size={iconSize} />
    </div>
  );
}
