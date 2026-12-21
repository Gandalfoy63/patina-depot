import { Button, cx, Logo } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ClipboardCheck,
  Flag,
  FolderInput,
  Gamepad2,
  HardDrive,
  Inbox,
  LayoutDashboard,
  LogIn,
  LogOut,
  type LucideIcon,
  Settings,
  Trophy,
  Users,
} from "lucide-react";
import { NavLink, Outlet } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api, setCsrfToken } from "../lib/api";
import { keys } from "../lib/queries";

type Section = { to: string; label: string; icon: LucideIcon; count?: number };

export function Shell({ username }: { username: string }) {
  const { t } = useI18n();
  const client = useQueryClient();
  const dashboard = useQuery({ queryKey: keys.dashboard, queryFn: api.dashboard });
  const pending = dashboard.data?.pending;
  const signOut = useMutation({
    mutationFn: api.signOut,
    onSettled: () => {
      setCsrfToken(null);
      client.clear();
      client.setQueryData(keys.session, null);
    },
  });
  const sections: Section[] = [
    { to: "/", label: t("nav-dashboard"), icon: LayoutDashboard },
    {
      to: "/games",
      label: t("nav-games"),
      icon: Gamepad2,
      count: pending ? pending.games_to_review : undefined,
    },
    { to: "/imports", label: t("nav-imports"), icon: FolderInput },
    { to: "/storage", label: t("nav-storage"), icon: HardDrive },
    { to: "/users", label: t("nav-users"), icon: Users },
    {
      to: "/requests",
      label: t("nav-requests"),
      icon: Inbox,
      count: pending?.requests_to_approve,
    },
    {
      to: "/setup-reports",
      label: t("nav-setup-reports"),
      icon: ClipboardCheck,
      count: pending?.setup_reports,
    },
    {
      to: "/chat-reports",
      label: t("nav-chat-reports"),
      icon: Flag,
      count: pending?.chat_reports,
    },
    { to: "/challenges", label: t("nav-challenges"), icon: Trophy },
    {
      to: "/discord",
      label: t("nav-discord"),
      icon: LogIn,
      count: pending?.discord_requests,
    },
    { to: "/settings", label: t("nav-settings"), icon: Settings },
  ];

  return (
    <div className="grid h-full grid-cols-[16rem_1fr]">
      <nav
        aria-label={t("nav-label")}
        className="flex flex-col gap-1 border-r border-border bg-surface p-3"
      >
        <div className="mb-4 flex items-center gap-2 px-2 py-2">
          <Logo size={24} />
          <span className="text-fg-muted">{t("app-name")}</span>
        </div>
        {sections.map(({ to, label, icon: Icon, count }) => (
          <NavLink
            key={to}
            to={to}
            end={to === "/"}
            className={({ isActive }) =>
              cx(
                "flex h-10 items-center gap-3 rounded-md px-3 font-semibold outline-none focus-visible:ring-2 focus-visible:ring-accent",
                isActive ? "bg-surface-hover text-fg" : "text-fg-muted hover:bg-surface-hover",
              )
            }
          >
            <Icon size={18} aria-hidden />
            <span className="flex-1">{label}</span>
            {count ? (
              <span className="rounded-sm bg-accent px-1.5 text-xs text-on-accent tabular-nums">
                {count}
              </span>
            ) : null}
          </NavLink>
        ))}
        <div className="mt-auto flex flex-col gap-2 border-t border-border pt-3">
          <p className="truncate px-3 text-fg-muted">{t("signed-in-as", { username })}</p>
          <Button
            variant="ghost"
            className="justify-start"
            icon={LogOut}
            isLoading={signOut.isPending}
            onClick={() => signOut.mutate()}
          >
            {t("action-sign-out")}
          </Button>
        </div>
      </nav>
      <main className="min-w-0 overflow-y-auto">
        <div className="mx-auto flex max-w-6xl flex-col gap-6 p-8">
          <Outlet />
        </div>
      </main>
    </div>
  );
}
