/* tslint:disable */
/* eslint-disable */

/**
 * Junta textos, QR Codes, consulta oficial e duplicidade e decide o status.
 * Recebe e devolve JSON (`EntradaConsolidacao` → `Resultado`).
 */
export function consolidar(entrada_json: string): string;

/**
 * `{formato, mime, tamanho, sha256}` ou erro se não for PDF/PNG/JPEG/WebP.
 */
export function detectar_formato(bytes: Uint8Array | number[]): string;

/**
 * QR Codes de uma imagem PNG, JPEG ou WebP.
 */
export function ler_qr(bytes: Uint8Array | number[]): string;

/**
 * Leitura rápida de um quadro da câmera (RGBA), uma variação por chamada.
 */
export function ler_qr_quadro(rgba: Uint8Array | number[], largura: number, altura: number, variante: number): string;

/**
 * QR Codes de um `ImageData` de canvas (RGBA), sem recodificar em PNG.
 */
export function ler_qr_rgba(rgba: Uint8Array | number[], largura: number, altura: number): string;

/**
 * Texto nativo do PDF, por página, com a indicação de quais precisam de OCR.
 */
export function texto_pdf(bytes: Uint8Array | number[]): string;

/**
 * `true` se a URL é de domínio fiscal oficial e pode ir para a consulta.
 */
export function url_autorizada(url: string): boolean;

/**
 * Valida uma chave de acesso (NF-e, NFC-e ou NFS-e nacional).
 */
export function validar_chave(texto: string): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly consolidar: (a: number, b: number) => [number, number, number, number];
    readonly detectar_formato: (a: number, b: number) => [number, number, number, number];
    readonly ler_qr: (a: number, b: number) => [number, number, number, number];
    readonly ler_qr_quadro: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly ler_qr_rgba: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly texto_pdf: (a: number, b: number) => [number, number, number, number];
    readonly url_autorizada: (a: number, b: number) => number;
    readonly validar_chave: (a: number, b: number) => [number, number, number, number];
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
