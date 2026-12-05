import { useT } from "@aquarium/i18n/use-locale";
import { useNotificationInbox } from "@aquarium/api-client";
import {
  streamBadge,
  useDebugMode,
  useTelemetryStream,
} from "@aquarium/view-model";
import {
  Activity,
  Bell,
  BookOpen,
  Gauge,
  Lightbulb,
  Settings,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import type { ReactNode } from "react";
import { NavLink } from "react-router-dom";
import { Badge } from "@/components/atoms";
import { DebugBanner } from "@/components/molecules/DebugBanner/DebugBanner";
import { LanguageSwitcher } from "@/components/molecules/LanguageSwitcher/LanguageSwitcher";
import { Sidebar } from "@/components/organisms/SideBar/SideBar";
import { useDevice } from "@/providers/AppProviders";
import { navItems } from "./nav-items";
import { useNotificationToasts } from "./use-notification-toasts";
import "./Layout.scss";

const ICONS: Record<string, LucideIcon> = {
  "/notifications": Bell,
  "/": Gauge,
  "/lighting": Lightbulb,
  "/history": Activity,
  "/settings": Settings,
  "/debug": Wrench,
  "/docs": BookOpen,
};

export function Layout({ children }: { children: ReactNode }) {
  const t = useT();
  const { transport } = useDevice();
  const stream = useTelemetryStream(transport);
  const badge = streamBadge(stream.status, t);
  const debug = useDebugMode(transport);
  const inbox = useNotificationInbox("").data;
  useNotificationToasts(inbox);
  const unread = inbox?.unread ?? 0;

  return (
    <div className="layout">
      <Sidebar>
        <div className="sidebar__header">
          <span className="layout__brand">{t("common.appName")}</span>
          <Badge variant={badge.variant}>{badge.label}</Badge>
        </div>

        <nav className="sidebar__nav layout__nav" aria-label={t("nav.dashboard")}>
          {navItems(t, debug).map((item) => {
            const Icon = ICONS[item.to] ?? Gauge;

            return (
              <NavLink
                key={item.to}
                to={item.to}
                end={item.to === "/"}
                className={({ isActive }) =>
                  isActive
                    ? "layout__link layout__link--active"
                    : "layout__link"
                }
              >
                <Icon size={16} />
                <span>{item.label}</span>
                {item.to === "/notifications" && unread > 0 ? (
                  <Badge variant="warning">{unread}</Badge>
                ) : null}
              </NavLink>
            );
          })}
        </nav>

        <div className="sidebar__footer">
          <LanguageSwitcher />
        </div>
      </Sidebar>

      <main className="layout__main">
        {debug ? <DebugBanner /> : null}
        {children}
      </main>
    </div>
  );
}
