import { useRef } from 'react';

/** When the button that opened a dialog is gone, the focus stays in this cell. */
export function useFocusFallback() {
    const ref = useRef<HTMLDivElement>(null);
    /* After a moment: the dialog gives the focus back only once React has closed it. */
    const focusCell = () =>
        setTimeout(() => {
            if (document.activeElement === document.body) ref.current?.focus({ preventScroll: true });
        }, 100);
    return { ref, focusCell };
}
