import { Button, CountBadge, cx, DepotLogo, IconButton, SelectionMark } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ClipboardCheck,
  Flag,
  FolderInput,
  Gamepad2,
  HardDrive,
  HardDriveDownload,
  Inbox,
  LayoutDashboard,
  LogIn,
  LogOut,
  type LucideIcon,
  Menu,
  Settings,
  Stethoscope,
  Trophy,
  Users,
  X,
} from "lucide-react";
import { useState } from "react";
import { NavLink, Outlet } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api, setCsrfToken } from "../lib/api";
import { keys } from "../lib/queries";
import { useDisks } from "./disks/disk";
import { useDiskNotices } from "./disks/notices";
import { RestartProvider } from "./Restart";
import { DraftsProvider } from "./settings/drafts";

type Section = { to: string; label: string; icon: LucideIcon; count?: number };

export function Shell({ username }: { username: string }) {
  const { t } = useI18n();
  const client = useQueryClient();
  const dashboard = useQuery({ queryKey: keys.dashboard, queryFn: api.dashboard });
  const pending = dashboard.data?.pending;
  const disks = useDisks();
  useDiskNotices();
  // On a phone the sections are behind a button.
  const [isMenuOpen, setIsMenuOpen] = useState(false);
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
    {
      to: "/disks",
      label: t("nav-disks"),
      icon: HardDriveDownload,
      count: disks.data?.disks.reduce((sum, disk) => sum + disk.counts.to_answer, 0),
    },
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
    { to: "/diagnostics", label: t("nav-diagnostics"), icon: Stethoscope },
    { to: "/settings", label: t("nav-settings"), icon: Settings },
  ];

  return (
    <div className="grid h-full grid-rows-[auto_minmax(0,1fr)] md:grid-cols-[16rem_minmax(0,1fr)] md:grid-rows-1">
      <header className="flex items-center justify-between border-b border-border bg-surface px-4 py-2 md:hidden">
        <DepotLogo size={28} />
        <IconButton
          icon={isMenuOpen ? X : Menu}
          label={t(isMenuOpen ? "action-close-menu" : "action-open-menu")}
          aria-expanded={isMenuOpen}
          aria-controls="sections"
          onClick={() => setIsMenuOpen(!isMenuOpen)}
        />
      </header>
      <nav
        id="sections"
        aria-label={t("nav-label")}
        className={cx(
          "fade-in flex flex-col overflow-y-auto border-r border-border bg-surface p-3 max-md:row-start-2",
          !isMenuOpen && "max-md:hidden",
        )}
      >
        <div className="mb-4 px-2 py-2 max-md:hidden">
          <DepotLogo size={32} />
        </div>
        <div data-selection-track className="relative isolate flex flex-col gap-1">
          {sections.map(({ to, label, icon: Icon, count }) => (
            <NavLink
              key={to}
              to={to}
              end={to === "/"}
              onClick={() => setIsMenuOpen(false)}
              className={({ isActive }) =>
                cx(
                  "relative flex h-10 items-center gap-3 rounded-md px-3 font-semibold outline-none transition-colors duration-(--duration-fast) ease-standard focus-visible:ring-2 focus-visible:ring-accent",
                  isActive ? "text-fg" : "text-fg-muted hover:bg-surface-hover",
                )
              }
            >
              {({ isActive }) => (
                <>
                  {isActive && (
                    <SelectionMark className="inset-0 -z-10 rounded-md bg-surface-hover" />
                  )}
                  <Icon size={18} aria-hidden />
                  <span className="flex-1">{label}</span>
                  <CountBadge
                    count={count ?? 0}
                    className="rounded-sm bg-accent px-1.5 text-xs text-on-accent tabular-nums"
                  />
                </>
              )}
            </NavLink>
          ))}
        </div>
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
      {/* The padding keeps a focused field clear of the save bar of Settings. */}
      <main
        data-page
        className={cx(
          "relative min-w-0 scroll-pb-32 overflow-y-auto",
          isMenuOpen && "max-md:hidden",
        )}
      >
        <DraftsProvider>
          <RestartProvider>
            {(banner) => (
              <div className="mx-auto flex max-w-6xl flex-col gap-6 p-4 md:p-8">
                {banner}
                <Outlet />
              </div>
            )}
          </RestartProvider>
        </DraftsProvider>
      </main>
    </div>
  );
}
