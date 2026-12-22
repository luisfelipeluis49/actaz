import inertia from '@inertiajs/vite';
import tailwindcss from '@tailwindcss/vite';
import { wgslVitePlugin } from '@vgpu/wgsl/loader-vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { defineConfig, lazyPlugins } from 'vite-plus';

export default defineConfig({
    lint: {
        // The Liquid Glass kit is vendored verbatim (its one rule): never reformat or lint-fix it.
        ignorePatterns: [
            'public/**',
            'bootstrap/ssr/**',
            'storage/**',
            'target/**',
            'resources/js/components/liquid-glass/**',
            'deploy/cloudflare-marketing/dist/**',
            'deploy/cloudflare-marketing/.wrangler/**',
            'deploy/cloudflare-pdf/{build,.wrangler}/**',
            'deploy/aws-pdf/build/**',
        ],
        options: { denyWarnings: true, typeAware: true, typeCheck: true },
    },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        ignorePatterns: [
            '**/*.md',
            'resources/views/**',
            'resources/js/components/liquid-glass/**',
            'deploy/cloudflare-marketing/dist/**',
            'deploy/cloudflare-marketing/.wrangler/**',
            'deploy/cloudflare-pdf/{build,.wrangler}/**',
            'deploy/aws-pdf/build/**',
        ],
    },
    plugins: lazyPlugins(() => [
        laravel({
            input: 'resources/js/app.tsx',
            refresh: ['resources/views/**'],
            // The Rust server uses HTTP by default.
            detectTls: false,
        }),
        inertia(),
        react(),
        tailwindcss(),
        wgslVitePlugin(),
    ]),
    server: {
        host: 'localhost',
        // The app writes to storage/ and Cargo to target/: neither is a change to the frontend.
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
});
