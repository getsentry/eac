import type {ComponentProps} from 'react';
import NextLink from 'next/link';
import {cn} from '@/lib/utils';

const linkClassName = 'rounded-[2px] text-link hover:text-link-hover focus-visible:text-link-hover';

/** An in-app link, navigated client-side by next/link. */
function Link({className, ...props}: ComponentProps<typeof NextLink>) {
  return <NextLink className={cn(linkClassName, className)} {...props} />;
}

/** A link that leaves the app, opened in a new tab. */
function ExternalLink({className, ...props}: ComponentProps<'a'>) {
  return (
    <a
      target="_blank"
      rel="noreferrer noopener"
      className={cn(linkClassName, className)}
      {...props}
    />
  );
}

export {ExternalLink, Link};
