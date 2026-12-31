// What the tests use of Khronos' glTF validator, which brings no types.
declare module 'gltf-validator' {
  export interface Report {
    issues: { numErrors: number; numWarnings: number; numInfos: number; numHints: number; messages: { code: string; message: string; pointer?: string }[] };
    info: { totalTriangleCount: number; drawCallCount: number; materialCount: number };
  }
  export function validateBytes(data: Uint8Array): Promise<Report>;
}
