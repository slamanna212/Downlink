// Small building blocks shared by the phone remote's screens.
import type { ReactNode } from 'react';
import { IconArrowRight, IconBackspace, IconCheck, IconX } from '@tabler/icons-react';
import { create } from 'zustand';
import { Icon, type TablerIcon } from '../components/Icon/Icon';
import { t } from '../lib/i18n';
import classes from './Remote.module.css';

export type SheetKind = 'audio' | 'subs' | 'stream' | 'info' | 'keypad' | 'guide' | 'picker' | 'name';

export interface SheetState {
  sheet: SheetKind | null;
  /** Picker: add channels, or replace the channel in `slot`. */
  picker: { mode: 'add' } | { mode: 'replace'; slot: number };
  open: (sheet: SheetKind) => void;
  openPicker: (p: SheetState['picker']) => void;
  close: () => void;
}

export const useSheet = create<SheetState>((set) => ({
  sheet: null,
  picker: { mode: 'add' },
  open: (sheet) => set({ sheet }),
  openPicker: (picker) => set({ sheet: 'picker', picker }),
  close: () => set({ sheet: null }),
}));

const KEYS = ['1', '2', '3', '4', '5', '6', '7', '8', '9', 'del', '0', 'ok'] as const;

/** 3×4 number pad: digits, delete, enter. */
export function Keypad({ onDigit, onDelete, onEnter, canEnter }: { onDigit: (d: string) => void; onDelete: () => void; onEnter: () => void; canEnter: boolean }) {
  return (
    <div className={classes.keypad}>
      {KEYS.map((k) =>
        k === 'del' ? (
          <button key={k} type="button" className={classes.key} data-kind="del" aria-label={t('remote.key.delete')} onClick={onDelete}>
            <Icon icon={IconBackspace} size={24} />
          </button>
        ) : k === 'ok' ? (
          <button key={k} type="button" className={classes.key} data-kind="ok" aria-label={t('remote.key.enter')} disabled={!canEnter} onClick={onEnter}>
            <Icon icon={IconArrowRight} size={24} />
          </button>
        ) : (
          <button key={k} type="button" className={classes.key} onClick={() => onDigit(k)}>
            {k}
          </button>
        ),
      )}
    </div>
  );
}

/** A full-width row with a label, help line and a switch (role="switch"). */
export function SwitchRow({ label, help, on, onToggle }: { label: string; help?: string; on: boolean; onToggle: () => void }) {
  return (
    <button type="button" role="switch" aria-checked={on} className={classes.switchRow} onClick={onToggle}>
      <span className={classes.switchText}>
        <span className={classes.listLabel}>{label}</span>
        {help && <span className={classes.muted}>{help}</span>}
      </span>
      <span className={classes.switchTrack} aria-hidden />
    </button>
  );
}

/** Bottom sheet: dimmed backdrop, grab handle, title, close button. */
export function Sheet({ title, sub, tall, tools, footer, children }: { title: string; sub?: string; tall?: boolean; tools?: ReactNode; footer?: ReactNode; children: ReactNode }) {
  const close = useSheet((s) => s.close);
  return (
    <div className={classes.sheetLayer}>
      <div className={classes.backdrop} onClick={close} aria-hidden />
      <div className={classes.sheet} data-tall={tall || undefined} role="dialog" aria-modal="true" aria-label={title}>
        <div className={classes.grab} aria-hidden>
          <span />
        </div>
        <div className={classes.sheetHead}>
          <span className={classes.switchText}>
            <span className={classes.sheetTitle}>{title}</span>
            {sub && <span className={classes.muted}>{sub}</span>}
          </span>
          <button type="button" className={classes.iconBtn} aria-label={t('common.close')} onClick={close}>
            <Icon icon={IconX} size={20} />
          </button>
        </div>
        {tools && <div className={classes.sheetTools}>{tools}</div>}
        <div className={classes.sheetBody}>{children}</div>
        {footer && <div className={classes.sheetFoot}>{footer}</div>}
      </div>
    </div>
  );
}

/** One choice in a list sheet, with a check when it is the current one. */
export function PickRow({ label, extra, meta, selected, onPick }: { label: string; extra?: string | null; meta?: string | null; selected: boolean; onPick: () => void }) {
  return (
    <button type="button" className={classes.pick} aria-current={selected} onClick={onPick}>
      <span className={classes.pickCheck}>{selected && <Icon icon={IconCheck} size={20} />}</span>
      <span className={classes.pickText}>
        <span style={{ fontWeight: selected ? 600 : 500 }}>
          {label}
          {extra && <span className={classes.muted}> · {extra}</span>}
        </span>
        {meta && <span className={classes.muted}>{meta}</span>}
      </span>
    </button>
  );
}

/** A big square-ish action tile (icon over a short label). */
export function ActionTile({ icon, label, pressed, onClick, className = classes.action, danger }: { icon: TablerIcon; label: string; pressed?: boolean; onClick: () => void; className?: string; danger?: boolean }) {
  return (
    <button type="button" className={className} aria-pressed={pressed} data-danger={danger || undefined} onClick={onClick}>
      <Icon icon={icon} size={20} />
      <span>{label}</span>
    </button>
  );
}
