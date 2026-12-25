import { NodeTypes } from '@vue/compiler-core';
import type { CompilerOptions } from 'vue/compiler-sfc';
import type { Plugin } from 'vite';

type NodeTransform = NonNullable<CompilerOptions['nodeTransforms']>[number];

export const TEST_ID_ATTRIBUTE = 'data-testid';

/** Removes data-testid from the Vue templates of production builds, tests keep it. */
export const stripTestIdsNodeTransform: NodeTransform = (node) => {
  if (node.type !== NodeTypes.ELEMENT) {
    return;
  }

  node.props = node.props.filter((prop) => {
    if (prop.type === NodeTypes.ATTRIBUTE) {
      return prop.name !== TEST_ID_ATTRIBUTE;
    }

    return !(
      prop.name === 'bind' &&
      prop.arg?.type === NodeTypes.SIMPLE_EXPRESSION &&
      prop.arg.isStatic &&
      prop.arg.content === TEST_ID_ATTRIBUTE
    );
  });
};

export function stripTestIds(): Plugin {
  return {
    name: 'kickstart:strip-test-ids',
    apply: 'build',
    enforce: 'post',
    transformIndexHtml(html) {
      return html.replaceAll(new RegExp(`\\s${TEST_ID_ATTRIBUTE}="[^"]*"`, 'g'), '');
    },
  };
}
