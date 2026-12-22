// Helpers of the finance and hours tests: a signed-in person, and the page driven as a person would.
import { act } from './dom.mjs';
import { setPage } from './inertia-stub.mjs';

export const ALIAS = { '@inertiajs/react': 'tests/support/inertia-finance-stub.mjs' };

export const auth = (permissions, isAdministrator = false) => ({
    user: { name: 'Ana Souza', email: 'ana@escritorio.test' },
    permissions,
    can_receive_follow_ups: false,
    is_administrator: isAdministrator,
});

export function signIn(url, permissions, { isAdministrator = false, props = {} } = {}) {
    globalThis.__INERTIA_ERRORS__ = undefined;
    setPage({ url, props: { auth: auth(permissions, isAdministrator), ...props } });
}

/** Makes it this moment for as long as the test file runs. */
export function freezeClock(moment) {
    const now = Date.parse(moment);
    globalThis.Date = class extends Date {
        constructor(...parts) {
            super(...(parts.length > 0 ? parts : [now]));
        }

        static now() {
            return now;
        }
    };
}

/** The calls the page made to the server since the last look. */
export const takeCalls = () => globalThis.__INERTIA_CALLS__.splice(0);

const PROTOTYPES = { SELECT: 'HTMLSelectElement', TEXTAREA: 'HTMLTextAreaElement' };

export function fill(field, value) {
    const { prototype } = window[PROTOTYPES[field.tagName] ?? 'HTMLInputElement'];
    return act(() => {
        Object.getOwnPropertyDescriptor(prototype, 'value').set.call(field, value);
        field.dispatchEvent(new window.Event(field.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
    });
}

const text = (element) => element.textContent.trim();

/** The button, link or menu item with this text, or whose accessible name starts with it. */
export function control(name, root = document) {
    const all = [...root.querySelectorAll('button, a, [role="menuitem"], [role="tab"]')];
    const exact = all.find((element) => text(element) === name || element.getAttribute('aria-label') === name);
    return exact ?? all.find((element) => (element.getAttribute('aria-label') ?? '').startsWith(name));
}

export const press = (name, root) => act(() => control(name, root).click());

/** The field a label names. */
export function field(name, root = document) {
    const label = [...root.querySelectorAll('label')].find((element) => text(element).replace(/\s*\*$/, '') === name);
    return label && (document.getElementById(label.htmlFor) ?? label.querySelector('input, select, textarea'));
}

/** Compared in place of the element: a failed assertion prints what it was given, and a DOM node never ends. */
export const isThere = (element) => Boolean(element);

export const dialog = () => document.querySelector('dialog[open]');

export const submit = () =>
    act(() =>
        dialog()
            .querySelector('form')
            .dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })),
    );

/** Closes what a save announced, so no timer of it outlives the test. */
export const dismissToasts = () =>
    act(() => document.querySelectorAll('button[aria-label="Fechar notificação"]').forEach((button) => button.click()));
