import { Switch } from '@mantine/core';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { invoke } from '../../api/ipc';
import { useSettings } from '../../api/queries';
import type { AppSettings } from '../../api/types';
import { SettingRow } from '../../components/SettingRow/SettingRow';
import { SkeletonList } from '../../components/Skeleton/SkeletonRow';
import { t } from '../../lib/i18n';
import { Section } from './Section';

export type DiscordPrefs = Required<Pick<AppSettings, 'discordPresence' | 'discordPresenceHideDetails' | 'discordPresenceButton'>>;

/** Defaults match core's `default_settings`: on, full details, with the button. */
export function discordPrefs(s: Partial<AppSettings>): DiscordPrefs {
  return {
    discordPresence: s.discordPresence ?? true,
    discordPresenceHideDetails: s.discordPresenceHideDetails ?? false,
    discordPresenceButton: s.discordPresenceButton ?? true,
  };
}

/** The rows on their own (Storybook renders them without a backend). */
export function DiscordSettings({ value, onChange, saving = false }: { value: DiscordPrefs; onChange: (patch: Partial<DiscordPrefs>) => void; saving?: boolean }) {
  const off = !value.discordPresence;
  return (
    <Section title={t('settings.discord')} help={t('settings.discord.help')}>
      <SettingRow label={t('settings.discord.enable')} help={t('settings.discord.enable.help')} wide>
        <Switch
          aria-label={t('settings.discord.enable')}
          checked={value.discordPresence}
          disabled={saving}
          onChange={(e) => onChange({ discordPresence: e.currentTarget.checked })}
        />
      </SettingRow>
      <SettingRow label={t('settings.discord.hideDetails')} help={t('settings.discord.hideDetails.help')} wide>
        <Switch
          aria-label={t('settings.discord.hideDetails')}
          checked={value.discordPresenceHideDetails}
          disabled={saving || off}
          onChange={(e) => onChange({ discordPresenceHideDetails: e.currentTarget.checked })}
        />
      </SettingRow>
      <SettingRow label={t('settings.discord.button')} help={t('settings.discord.button.help')} wide>
        <Switch
          aria-label={t('settings.discord.button')}
          checked={value.discordPresenceButton}
          disabled={saving || off}
          onChange={(e) => onChange({ discordPresenceButton: e.currentTarget.checked })}
        />
      </SettingRow>
    </Section>
  );
}

/** Settings → Discord: Rich Presence (`settings.discord`). */
export function DiscordSection() {
  const { data } = useSettings();
  const qc = useQueryClient();
  const save = useMutation({
    mutationFn: (patch: Partial<DiscordPrefs>) => invoke('set_settings', { patch }),
    onSuccess: (s) => qc.setQueryData(['settings'], s),
  });
  if (!data) return <SkeletonList rows={3} label={t('loading.generic')} />;
  return <DiscordSettings value={discordPrefs(data)} onChange={(p) => save.mutate(p)} saving={save.isPending} />;
}
