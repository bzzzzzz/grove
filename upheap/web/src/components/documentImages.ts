import type { ImageResolver } from "@grove/web-shared/Markdown";

const IMAGE_ADDRESS = /^image:([0-9a-f]{64})$/;

/**
 * A document's images for `Markdown`: an `image:<sha256>` address loads from `images(sha)`, the item's own images
 * endpoint, and no other address loads. Where a page gives none, an `image:` address reads as its alt text.
 */
export function documentImages(images: (sha: string) => string): ImageResolver {
  return (address) => {
    const sha = IMAGE_ADDRESS.exec(address)?.[1];
    return sha === undefined ? undefined : images(sha);
  };
}
