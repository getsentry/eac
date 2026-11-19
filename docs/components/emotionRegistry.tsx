'use client';

import {useState} from 'react';
import createCache from '@emotion/cache';
import {CacheProvider} from '@emotion/react';
import {useServerInsertedHTML} from 'next/navigation';

/**
 * Collects the styles Emotion inserts while a page renders on the server and
 * flushes them into the HTML stream, so Scraps components arrive styled.
 */
export function EmotionRegistry({children}: {children: React.ReactNode}) {
  const [registry] = useState(() => {
    const cache = createCache({key: 'scraps'});
    cache.compat = true;
    const prevInsert = cache.insert;
    let inserted: string[] = [];
    cache.insert = (...args) => {
      const serialized = args[1];
      if (cache.inserted[serialized.name] === undefined) {
        inserted.push(serialized.name);
      }
      return prevInsert(...args);
    };
    const flush = () => {
      const prev = inserted;
      inserted = [];
      return prev;
    };
    return {cache, flush};
  });

  useServerInsertedHTML(() => {
    const names = registry.flush();
    if (names.length === 0) {
      return null;
    }
    let styles = '';
    for (const name of names) {
      const style = registry.cache.inserted[name];
      if (typeof style === 'string') {
        styles += style;
      }
    }
    return (
      <style
        key={registry.cache.key}
        data-emotion={`${registry.cache.key} ${names.join(' ')}`}
        dangerouslySetInnerHTML={{__html: styles}}
      />
    );
  });

  return <CacheProvider value={registry.cache}>{children}</CacheProvider>;
}
