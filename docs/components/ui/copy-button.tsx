'use client';

import {useState, type ComponentProps} from 'react';
import {IconCheck, IconCopy} from '@tabler/icons-react';
import {Button} from '@/components/ui/button';

/** An icon button that copies `text` to the clipboard. */
export function CopyButton({
  text,
  variant = 'outline',
  size = 'icon-sm',
  ...props
}: {text: string} & Omit<ComponentProps<typeof Button>, 'children' | 'onClick'>) {
  const [copied, setCopied] = useState(false);

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return;
    }
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  }

  return (
    <Button variant={variant} size={size} onClick={() => void copy()} {...props}>
      {copied ? <IconCheck /> : <IconCopy />}
    </Button>
  );
}
