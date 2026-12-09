import type { Genre } from '../../api/types';
import { t } from '../../lib/i18n';
import { GENRE_LABEL } from '../../lib/guidePrefs';
import classes from './GenreChip.module.css';

export interface GenreChipProps {
  genre: Genre;
  /** The color to paint it with (a `var(--dl-genre-*)`), as resolved from the guide settings. */
  color: string;
}

/** A programme's genre bucket in its guide color: the legend for the guide's block stripes. */
export function GenreChip({ genre, color }: GenreChipProps) {
  return (
    <span className={classes.chip} style={{ ['--g' as string]: color }} data-genre={genre}>
      <span className={classes.swatch} aria-hidden />
      {t(GENRE_LABEL[genre])}
    </span>
  );
}
