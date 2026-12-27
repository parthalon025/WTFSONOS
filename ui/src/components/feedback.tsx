// What the interface says back: errors, confirmations, empty and loading places.
import { type ReactNode, useId, useLayoutEffect, useRef } from 'react';

import type { ErrorReport } from '../contract';
import { useApp } from '../state';
import { Button, IconButton } from './controls';

export function Notice({
  report,
  title,
  children,
}: {
  report: ErrorReport;
  title?: string;
  children?: ReactNode;
}) {
  return (
    <div className="notice warn" role="alert">
      <div>
        {title && <p className="label">{title}</p>}
        <p>{report.message}</p>
        <p className="muted small">{report.nextStep}</p>
      </div>
      {children}
    </div>
  );
}

/** The error of the last command, and the confirmation of the last action. */
export function Toasts() {
  const { failure, said, dismiss } = useApp();
  return (
    <div className="toasts">
      {failure && (
        <Notice report={failure}>
          <IconButton label="Dismiss" icon="close" onClick={dismiss} />
        </Notice>
      )}
      {/* Always present, so that screen readers announce what is put into it. */}
      <div role="status">
        {said && (
          <p className="notice">
            <span>{said}</span>
          </p>
        )}
      </div>
    </div>
  );
}

export function Loading({ children = 'Loading…' }: { children?: ReactNode }) {
  return (
    <div className="stack" role="status">
      <p className="muted">{children}</p>
      <div className="progress" aria-hidden="true" />
    </div>
  );
}

/** Text such as a report or a file. It can take focus, so that the keyboard can scroll it. */
export function Code({ label, children }: { label: string; children: ReactNode }) {
  return (
    // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a region that scrolls needs focus
    <pre role="region" aria-label={label} tabIndex={0}>
      {children}
    </pre>
  );
}

export function Empty({ children }: { children: ReactNode }) {
  return <p className="muted">{children}</p>;
}

/** Loading, then an error with a retry, then the content. */
export function Loaded<T>({
  data,
  error,
  reload,
  children,
}: {
  data: T | null;
  error: ErrorReport | null;
  reload: () => void;
  children: (data: T) => ReactNode;
}) {
  return (
    <>
      {error && (
        <Notice report={error}>
          <Button onClick={reload}>Try again</Button>
        </Notice>
      )}
      {data !== null ? children(data) : !error && <Loading />}
    </>
  );
}

/** A question that must be answered before something that is hard to undo. */
export function Confirm({
  title,
  action,
  onConfirm,
  onClose,
  children,
}: {
  title: string;
  action: string;
  onConfirm: () => void;
  onClose: () => void;
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useId();

  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element) return;
    const opener = document.activeElement;
    // jsdom has no modal dialogs.
    const modal = 'showModal' in HTMLDialogElement.prototype;
    if (modal) element.showModal();
    else element.setAttribute('open', '');
    return () => {
      // Only `close` ends the modal state, and until then nothing outside can take focus.
      if (modal) element.close();
      else element.removeAttribute('open');
      if (opener instanceof HTMLElement) opener.focus();
    };
  }, []);

  return (
    // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- Escape closes it
    <dialog
      ref={dialog}
      aria-labelledby={heading}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onKeyDown={(event) => {
        if (event.key !== 'Escape') return;
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }}
    >
      <div className="stack">
        <h2 id={heading}>{title}</h2>
        {children}
        <div className="row end">
          <Button onClick={onClose}>Cancel</Button>
          <Button
            tone="primary"
            onClick={() => {
              onConfirm();
              onClose();
            }}
          >
            {action}
          </Button>
        </div>
      </div>
    </dialog>
  );
}
