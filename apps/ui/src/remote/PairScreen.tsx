import { useState } from 'react';
import logo from '../assets/logo.svg';
import { t } from '../lib/i18n';
import { pair } from './connection';
import { Keypad } from './ui';
import classes from './Remote.module.css';

const LENGTH = 4;

/** First visit: type the 4-digit code from Settings → Remote. */
export function PairScreen() {
  const [digits, setDigits] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (code: string) => {
    if (code.length !== LENGTH || busy) return;
    setBusy(true);
    const r = await pair(code);
    setBusy(false);
    if (r.ok) return;
    setDigits('');
    if (r.reason === 'wrong') setError(t('remote.connect.wrong'));
    else if (r.reason === 'locked') setError(t('remote.connect.locked', { secs: r.secs }));
    else if (r.reason === 'failed') setError(t('remote.connect.failed', { message: r.message }));
    else setError(t('remote.connect.unreachable'));
  };

  const add = (d: string) => {
    if (digits.length >= LENGTH) return;
    const next = digits + d;
    setError(null);
    setDigits(next);
    if (next.length === LENGTH) void submit(next);
  };

  return (
    <div className={classes.pair}>
      <div className={classes.pairHead}>
        <img src={logo} alt="" className={classes.pairLogo} />
        <div className={classes.pairTitle}>{t('remote.connect.title')}</div>
        <div className={`${classes.mono} ${classes.muted}`}>{location.host}</div>
        <div className={classes.pairHelp}>{t('remote.connect.help')}</div>
        <div className={classes.codeBoxes} aria-live="polite" aria-label={t('remote.code')}>
          {Array.from({ length: LENGTH }, (_, i) => (
            <div key={i} className={classes.codeBox} data-active={i === digits.length || undefined}>
              {digits[i] ?? ''}
            </div>
          ))}
        </div>
        <div className={classes.pairError} role="alert">{error}</div>
      </div>
      <Keypad onDigit={add} onDelete={() => setDigits((d) => d.slice(0, -1))} onEnter={() => void submit(digits)} canEnter={digits.length === LENGTH && !busy} />
    </div>
  );
}
