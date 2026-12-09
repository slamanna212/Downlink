import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Select, Switch, TextInput } from '@mantine/core';
import { IconPlus, IconTrash } from '@tabler/icons-react';
import { invoke } from '../../api/ipc';
import { useSettings } from '../../api/queries';
import type { Genre, GuideBadge, GuideSettings } from '../../api/types';
import { DLButton } from '../../components/DLButton/DLButton';
import { DLIconButton } from '../../components/DLIconButton/DLIconButton';
import { GenreChip } from '../../components/GenreChip/GenreChip';
import { SettingRow } from '../../components/SettingRow/SettingRow';
import { SkeletonList } from '../../components/Skeleton/SkeletonRow';
import { StatusBadge } from '../../components/StatusBadge/StatusBadge';
import { DEFAULT_GENRES, GENRE_LABEL, GENRES, GUIDE_BADGES, genreToken, resolveGuidePrefs } from '../../lib/guidePrefs';
import { t, type MessageKey } from '../../lib/i18n';
import { Section } from './Section';
import classes from './Settings.module.css';

const BADGE_LABEL: Record<GuideBadge, MessageKey> = {
  live: 'settings.guide.badge.live',
  new: 'settings.guide.badge.new',
  premiere: 'settings.guide.badge.premiere',
  finale: 'settings.guide.badge.finale',
  lastChance: 'settings.guide.badge.lastChance',
  repeat: 'settings.guide.badge.repeat',
};

/** Most custom rules kept (core reads at most 200). */
const MAX_RULES = 50;

/** The color swatch shown beside a genre name in the color picker. */
function Swatch({ genre }: { genre: Genre }) {
  return <span className={classes.swatch} style={{ ['--g' as string]: genreToken(genre) }} aria-hidden />;
}

const colorOptions = () => GENRES.map((g) => ({ value: g, label: t(GENRE_LABEL[g]) }));

/** Settings → Guide: programme badges and color by category (`settings.guide`). */
export function GuideSection() {
  const { data } = useSettings();
  const qc = useQueryClient();
  const hasCategories = useQuery({ queryKey: ['catalog', 'guideHasCategories'], queryFn: () => invoke('guide_has_categories', {}) });
  const save = useMutation({
    mutationFn: (guide: GuideSettings) => invoke('set_settings', { patch: { guide } }),
    onSuccess: (s) => {
      qc.setQueryData(['settings'], s);
      // Genres are classified in core: refetch whatever shows programmes.
      void qc.invalidateQueries({ queryKey: ['catalog'] });
    },
  });
  const [ruleText, setRuleText] = useState('');
  const [ruleGenre, setRuleGenre] = useState<Genre>('sports');
  if (!data) return <SkeletonList rows={4} label={t('loading.generic')} />;

  const g: GuideSettings = data.guide ?? {};
  const prefs = resolveGuidePrefs(g);
  const update = (next: GuideSettings) => save.mutate({ ...g, ...next });
  const setBadge = (b: GuideBadge, on: boolean) => update({ badges: { ...g.badges, [b]: on } });
  const setGenre = (genre: Genre, pref: { enabled?: boolean; color?: Genre }) =>
    update({ genres: { ...g.genres, [genre]: { ...g.genres?.[genre], ...pref } } });
  const rules = g.genreRules ?? [];
  const addRule = () => {
    const match = ruleText.trim();
    if (!match || rules.length >= MAX_RULES) return;
    update({ genreRules: [...rules, { match, genre: ruleGenre }] });
    setRuleText('');
  };

  return (
    <Section title={t('settings.guide')} help={t('settings.guide.help')}>
      <SettingRow label={t('settings.guide.showBadges')} help={t('settings.guide.showBadges.help')} wide>
        <Switch aria-label={t('settings.guide.showBadges')} checked={prefs.showBadges} onChange={(e) => update({ showBadges: e.currentTarget.checked })} />
      </SettingRow>
      {GUIDE_BADGES.map((b) => (
        <SettingRow key={b} label={t(BADGE_LABEL[b])} wide>
          <div className={classes.actions}>
            <StatusBadge kind={b} />
            <Switch
              aria-label={t(BADGE_LABEL[b])}
              checked={prefs.badges[b]}
              disabled={!prefs.showBadges}
              onChange={(e) => setBadge(b, e.currentTarget.checked)}
            />
          </div>
        </SettingRow>
      ))}

      <div className={classes.divider} />
      <SettingRow
        label={t('settings.guide.colors')}
        help={hasCategories.data === false ? t('settings.guide.colors.none') : t('settings.guide.colors.help')}
        wide
      >
        <Switch aria-label={t('settings.guide.colors')} checked={prefs.categoryColors} onChange={(e) => update({ categoryColors: e.currentTarget.checked })} />
      </SettingRow>
      {GENRES.map((genre) => {
        const pref = g.genres?.[genre];
        const enabled = pref?.enabled ?? DEFAULT_GENRES.has(genre);
        const color = pref?.color ?? genre;
        const name = t(GENRE_LABEL[genre]);
        return (
          <SettingRow key={genre} label={name} wide>
            <div className={classes.actions}>
              <GenreChip genre={genre} color={genreToken(color)} />
              <Select
                w={200}
                size="sm"
                aria-label={t('settings.guide.genreColor', { genre: name })}
                data={colorOptions()}
                value={color}
                allowDeselect={false}
                disabled={!prefs.categoryColors || !enabled}
                leftSection={<Swatch genre={color} />}
                renderOption={({ option }) => (
                  <span className={classes.swatchOption}>
                    <Swatch genre={option.value as Genre} />
                    {option.label}
                  </span>
                )}
                onChange={(v) => v && setGenre(genre, { color: v as Genre })}
              />
              <Switch
                aria-label={t('settings.guide.genreOn', { genre: name })}
                checked={enabled}
                disabled={!prefs.categoryColors}
                onChange={(e) => setGenre(genre, { enabled: e.currentTarget.checked })}
              />
            </div>
          </SettingRow>
        );
      })}
      <SettingRow label={t('settings.guide.reset')} help={t('settings.guide.reset.help')} wide>
        <DLButton variant="default" size="sm" onClick={() => update({ genres: {}, categoryColors: true })}>
          {t('settings.guide.reset.action')}
        </DLButton>
      </SettingRow>

      <div className={classes.divider} />
      <SettingRow label={t('settings.guide.rules')} help={t('settings.guide.rules.help')} wide>
        <form
          className={classes.inlineForm}
          onSubmit={(e) => {
            e.preventDefault();
            addRule();
          }}
        >
          <TextInput
            size="sm"
            aria-label={t('settings.guide.rules.match')}
            placeholder={t('settings.guide.rules.placeholder')}
            value={ruleText}
            maxLength={64}
            onChange={(e) => setRuleText(e.currentTarget.value)}
          />
          <Select
            w={180}
            size="sm"
            aria-label={t('settings.guide.rules.genre')}
            data={colorOptions()}
            value={ruleGenre}
            allowDeselect={false}
            onChange={(v) => v && setRuleGenre(v as Genre)}
          />
          <DLButton type="submit" variant="default" size="sm" icon={IconPlus} disabled={!ruleText.trim() || rules.length >= MAX_RULES}>
            {t('settings.guide.rules.add')}
          </DLButton>
        </form>
      </SettingRow>
      {rules.map((r, i) => (
        <SettingRow key={`${r.match}|${r.genre}|${i}`} label={t('settings.guide.rules.row', { match: r.match })} wide>
          <div className={classes.actions}>
            <GenreChip genre={r.genre} color={prefs.colors[r.genre] ?? genreToken(r.genre)} />
            <DLIconButton
              icon={IconTrash}
              variant="subtle"
              size="sm"
              label={t('settings.guide.rules.remove', { match: r.match })}
              onClick={() => update({ genreRules: rules.filter((_, j) => j !== i) })}
            />
          </div>
        </SettingRow>
      ))}
    </Section>
  );
}
