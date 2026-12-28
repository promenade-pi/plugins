import { bootView } from './bootstrap';
import { TreeView } from './TreeView';
import { looksLikeClustering, type TraceClustering } from './types';

/** Entry point for the dendrogram. */
bootView<TraceClustering>(
  looksLikeClustering,
  (payload) => <TreeView payload={payload} />,
  {
    title: 'No clustering in memory',
    body: 'This clustering has no result in memory — a derived artifact is recomputed '
      + 'rather than stored, so a reloaded session has to run the action again before '
      + 'this view can draw anything.',
  },
);
