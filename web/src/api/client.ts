// Thin typed fetch layer + React Query hooks. Types come from Rust (scripts/gen-types.sh).
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import type { Today } from './types/Today'
import type { NightListItem } from './types/NightListItem'
import type { NightDetail } from './types/NightDetail'
import type { TrendDay } from './types/TrendDay'
import type { Profile } from './types/Profile'
import type { Status } from './types/Status'
import type { SyncPlan } from './types/SyncPlan'
import type { IngestRequest } from './types/IngestRequest'
import type { IngestResult } from './types/IngestResult'

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, { ...init, headers: { 'content-type': 'application/json', ...init?.headers } })
  if (!res.ok) throw new Error((await res.text()) || `${res.status} ${res.statusText}`)
  return res.status === 202 ? (undefined as T) : res.json()
}

export const api = {
  today: () => request<Today>('/api/today'),
  nights: () => request<NightListItem[]>('/api/nights'),
  night: (date: string) => request<NightDetail>(`/api/nights/${date}`),
  trends: (days: number) => request<TrendDay[]>(`/api/trends?days=${days}`),
  profile: () => request<Profile>('/api/profile'),
  saveProfile: (p: Profile) => request<Profile>('/api/profile', { method: 'PUT', body: JSON.stringify(p) }),
  status: () => request<Status>('/api/status'),
  plan: (tz: string) => request<SyncPlan>(`/api/sync/plan?tz=${encodeURIComponent(tz)}`),
  ingest: (body: IngestRequest) => request<IngestResult>('/api/ingest', { method: 'POST', body: JSON.stringify(body) }),
  syncPi: () => request<void>('/api/sync/pi', { method: 'POST' }),
}

export const useToday = () => useQuery({ queryKey: ['today'], queryFn: api.today })
export const useNights = () => useQuery({ queryKey: ['nights'], queryFn: api.nights })
export const useNight = (date: string | undefined) =>
  useQuery({ queryKey: ['night', date], queryFn: () => api.night(date!), enabled: !!date })
export const useTrends = (days: number) => useQuery({ queryKey: ['trends', days], queryFn: () => api.trends(days) })
export const useProfile = () => useQuery({ queryKey: ['profile'], queryFn: api.profile })
export const useStatus = () => useQuery({ queryKey: ['status'], queryFn: api.status, refetchInterval: 30_000 })

export function useSaveProfile() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: api.saveProfile,
    onSuccess: () => qc.invalidateQueries(),
  })
}
