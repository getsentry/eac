'use client';

import {useState} from 'react';
import {usePathname} from 'next/navigation';
import {IconCheck, IconCopy} from '@tabler/icons-react';

import {Button} from '@/components/ui/button';

/** Copies the current page as Markdown (served at `/<slug>.md`), to paste into an agent. */
export function CopyPageButton() {
  const pathname = usePathname();
  const [copied, setCopied] = useState(false);

  async function copy() {
    // Hand the clipboard a promise rather than awaiting the fetch first, so
    // Safari still counts the write as part of the click.
    const text = fetch(`${pathname}.md`).then(async response => {
      if (!response.ok) {
        throw new Error(`${response.status} fetching ${pathname}.md`);
      }
      return new Blob([await response.text()], {type: 'text/plain'});
    });
    try {
      await navigator.clipboard.write([new ClipboardItem({'text/plain': text})]);
    } catch {
      return;
    }
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  }

  return (
    <>
      {/* Tells agents where the Markdown is. React moves it into <head>. */}
      <link rel="alternate" type="text/markdown" href={`${pathname}.md`} />
      <Button variant="outline" size="sm" className="mt-1.5" onClick={() => void copy()}>
        {copied ? <IconCheck data-icon="inline-start" /> : <IconCopy data-icon="inline-start" />}
        {copied ? 'Copied' : 'Copy page'}
      </Button>
    </>
  );
}
