// Who may use whom in the TypeScript of src (architecture.md, R1.3, R1.4, R2.2). Each rule names the folders and the
// rule it keeps; the crates' layers are checked by scripts/crate-layers.mjs.
/** @type {import('dependency-cruiser').IConfiguration} */
module.exports = {
  forbidden: [
    {
      name: 'shared-is-pure',
      comment: 'R1.3: src/shared imports nothing of the project, and only pure libraries.',
      severity: 'error',
      from: { path: '^src/shared' },
      to: { path: '^src/(?!shared)' },
    },
    {
      name: 'features-use-shared-only',
      comment: 'R1.3, R2.2: src/features imports src/shared only.',
      severity: 'error',
      from: { path: '^src/features' },
      to: { path: '^src/(?!shared|features)' },
    },
    {
      name: 'playground-runtime-uses-features-and-shared',
      comment:
        'R1.3: the playground runtime (src/main/playground, bundled for QuickJS by scripts/build-playground-runtime.mjs) imports features and shared.',
      severity: 'error',
      from: { path: '^src/main' },
      to: { path: '^src/(?!shared|features|main)' },
    },
    {
      name: 'ui-uses-features-and-shared',
      comment: 'R1.3: the window process imports features and shared, and reaches the rest through the bridge.',
      severity: 'error',
      from: { path: '^src/ui' },
      to: { path: '^src/(?!shared|features|ui)' },
    },
    {
      name: 'no-drivers',
      comment: 'R1.4: a driver is used only by the core (datardo-engines), never by the TypeScript of src.',
      severity: 'error',
      from: { path: '^src/' },
      to: { path: 'node_modules/(mongodb|redis|@redis|ssh2)/' },
    },
    {
      name: 'react-in-ui',
      comment: 'R1.4: React, Radix and CodeMirror only in src/ui.',
      severity: 'error',
      from: { path: '^src/(?!ui)' },
      to: { path: 'node_modules/(react|react-dom|@radix-ui|@codemirror|@lezer|@tanstack|chart\\.js)/' },
    },
    {
      name: 'nothing-dead',
      comment:
        'M43: a file of src/features, src/shared or src/main is reached by the window (src/ui/main.tsx) or by the playground runtime (core/playground/js/entry.ts); what only the Rust core needs has no copy in TypeScript. src/features/runner/refuse.ts waits for M43 to decide runner.refuse.',
      severity: 'error',
      from: { path: '^(src/ui/main\\.tsx|core/playground/js/entry\\.ts)$' },
      to: { path: '^src/(features|shared|main)/', pathNot: '^src/features/runner/refuse\\.ts$', reachable: false },
    },
    {
      name: 'no-circular',
      comment: 'Modules do not import each other in a circle (imports of types alone are erased, and do not count).',
      severity: 'error',
      from: {},
      to: { circular: true, viaOnly: { dependencyTypesNot: ['type-only'] } },
    },
  ],
  options: {
    doNotFollow: { path: 'node_modules' },
    tsPreCompilationDeps: true,
    tsConfig: { fileName: 'tsconfig.json' },
    enhancedResolveOptions: { exportsFields: ['exports'], conditionNames: ['import', 'require', 'node', 'default'] },
  },
};
