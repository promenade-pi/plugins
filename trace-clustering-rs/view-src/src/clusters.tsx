import { bootView } from './bootstrap';
import { ClustersView } from './ClustersView';
import { looksLikeClustering, type TraceClustering } from './types';

/** Entry point for the cluster list. */
bootView<TraceClustering>(
  looksLikeClustering,
  (payload) => <ClustersView payload={payload} />,
  {
    title: 'No clustering in memory',
    body: 'This clustering has no result in memory — a derived artifact is recomputed '
      + 'rather than stored, so a reloaded session has to run the action again before '
      + 'this view can list anything.',
  },
);
