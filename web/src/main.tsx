import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { createRootRoute, createRoute, createRouter, Link, Outlet, RouterProvider } from '@tanstack/react-router'
import '@fontsource/barlow-condensed/600.css'
import '@fontsource-variable/dm-sans'
import './styles.css'
import { TodayPage } from './routes/Today'
import { SleepPage } from './routes/Sleep'
import { TrendsPage } from './routes/Trends'
import { SettingsPage } from './routes/Settings'
import { useStatus } from './api/client'
import { ago } from './format'

// Tab icons are decorative: each link carries its text label.
const icons = {
  today: <svg viewBox="0 0 24 24" aria-hidden><circle cx="12" cy="12" r="8" /><path d="M12 7v5l3 2" /></svg>,
  sleep: <svg viewBox="0 0 24 24" aria-hidden><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z" /></svg>,
  trends: <svg viewBox="0 0 24 24" aria-hidden><path d="M3 17l6-6 4 4 8-8" /><path d="M15 7h6v6" /></svg>,
  settings: <svg viewBox="0 0 24 24" aria-hidden><circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" /></svg>,
}

const STALE_S = 3 * 3600
const current = { 'aria-current': 'page' } as const

function Layout() {
  const status = useStatus()
  const last = status.data?.last_sync
  return (
    <>
      <a className="skip" href="#main">Skip to content</a>
      {/* Early in the DOM so keyboard users reach it before the page; CSS keeps it at the bottom. */}
      <nav className="tabs" aria-label="Main">
        <Link to="/" activeProps={current}>{icons.today}Today</Link>
        <Link to="/sleep" activeProps={current}>{icons.sleep}Sleep</Link>
        <Link to="/trends" activeProps={current}>{icons.trends}Trends</Link>
        <Link to="/settings" activeProps={current}>{icons.settings}Settings</Link>
      </nav>
      <div className="app">
        <header className="topbar">
          <Link to="/" className="brand">smartring<span>.</span></Link>
          {/* Flagged (bold + amber dot) once the last sync is over 3 h old: the data on screen may be behind. */}
          <small className={last && Date.now() / 1000 - last.started_at > STALE_S ? 'stale' : undefined}>{last ? `synced ${ago(last.started_at)}` : ''}</small>
        </header>
        <main id="main">
          <Outlet />
        </main>
      </div>
    </>
  )
}

const root = createRootRoute({ component: Layout })
const routeTree = root.addChildren([
  createRoute({ getParentRoute: () => root, path: '/', component: TodayPage }),
  createRoute({
    getParentRoute: () => root,
    path: '/sleep',
    validateSearch: (s: Record<string, unknown>): { date?: string } => (typeof s.date === 'string' ? { date: s.date } : {}),
    component: SleepPage,
  }),
  createRoute({ getParentRoute: () => root, path: '/trends', component: TrendsPage }),
  createRoute({ getParentRoute: () => root, path: '/settings', component: SettingsPage }),
])

const router = createRouter({ routeTree, defaultPreload: 'intent' })
declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router
  }
}

const queryClient = new QueryClient({ defaultOptions: { queries: { staleTime: 30_000, retry: 1 } } })

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  </StrictMode>,
)
