import { useEffect, useRef, useState } from 'react';

import { assistenteText as text } from '../../i18n/assistente';

function preferredMime(): string {
    if (MediaRecorder.isTypeSupported('audio/webm')) return 'audio/webm';
    return MediaRecorder.isTypeSupported('audio/ogg') ? 'audio/ogg' : '';
}

function isSupported(): boolean {
    return Boolean(window.MediaRecorder) && typeof navigator.mediaDevices?.getUserMedia === 'function';
}

/** Records until it is stopped, gives the microphone back and hands over what was said, if anything. */
function record(stream: MediaStream, finish: (file: File | null) => void): MediaRecorder {
    const mime = preferredMime();
    const recorder = mime ? new MediaRecorder(stream, { mimeType: mime }) : new MediaRecorder(stream);
    const chunks: Blob[] = [];
    recorder.ondataavailable = ({ data }) => {
        if (data.size > 0) chunks.push(data);
    };
    recorder.onstop = () => {
        stream.getTracks().forEach((track) => track.stop());
        const type = recorder.mimeType || mime || 'audio/webm';
        const name = `gravacao-${Date.now()}.${type.includes('ogg') ? 'ogg' : 'webm'}`;
        const sound = new Blob(chunks, { type });
        finish(sound.size > 0 ? new File([sound], name, { type }) : null);
    };
    recorder.start();
    return recorder;
}

/** A spoken request, as one more attachment. */
export function useRecorder(onRecorded: (file: File) => void, onError: (words: string) => void) {
    const [recording, setRecording] = useState(false);
    const current = useRef<MediaRecorder | null>(null);
    const latest = useRef(onRecorded);
    useEffect(() => {
        latest.current = onRecorded;
    });
    useEffect(() => () => current.current?.stop(), []);
    const start = async () => {
        if (!isSupported()) return onError(text.recordingUnsupported);
        try {
            const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
            current.current = record(stream, (file) => {
                current.current = null;
                setRecording(false);
                if (file) latest.current(file);
            });
            setRecording(true);
        } catch {
            onError(text.recordingDenied);
        }
    };
    return { recording, toggle: () => (recording ? current.current?.stop() : void start()) };
}
