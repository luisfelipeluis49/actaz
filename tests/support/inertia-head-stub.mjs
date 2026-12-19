// @inertiajs/react stand-in for the marketing-site tests (#210). Same as inertia-stub.mjs, except
// that <Head> renders its title and children into a [data-head] element (so SEO tags can be
// asserted) and useForm keeps local state and records post() calls in __INERTIA_CALLS__.
import { Children, createElement, Fragment, isValidElement, useState } from 'react';

export { Form, Link, router, setPage, usePage } from './inertia-stub.mjs';

/** Inertia's SSR head serializer prints `undefined` props literally (`name="undefined"`): forbid them. */
function assertNoUndefinedProps(children) {
    Children.forEach(children, (child) => {
        if (!isValidElement(child)) return;
        if (child.type === Fragment) return assertNoUndefinedProps(child.props.children);
        for (const [prop, value] of Object.entries(child.props)) {
            if (value === undefined)
                throw new Error(`<${String(child.type)}> in <Head> has an undefined "${prop}" prop`);
        }
    });
}

export function Head({ title, children }) {
    assertNoUndefinedProps(children);
    return createElement(
        'div',
        { 'data-head': '' },
        title ? createElement('title', null, title) : null,
        createElement(Fragment, null, children),
    );
}

export function useForm(initial) {
    const [data, setState] = useState(initial);
    return {
        data,
        errors: globalThis.__INERTIA_FORM_ERRORS__ ?? {},
        processing: false,
        setData: (key, value) => setState((current) => ({ ...current, [key]: value })),
        reset: () => setState(initial),
        post: (url, options) => globalThis.__INERTIA_CALLS__.push(['post', url, data, options]),
    };
}
