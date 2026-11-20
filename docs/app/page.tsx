import type {Metadata} from 'next';

import {Landing} from '@/components/landing';

export const metadata: Metadata = {
  title: {absolute: 'eac: evals as code'},
};

export default function Home() {
  return <Landing />;
}
