import { commands, type NodeSpeedResult } from '@/services/bindings'

export type { NodeSpeedResult } from '@/services/bindings'

export async function testNodeSpeed(
  groupName: string,
  proxyName: string,
): Promise<NodeSpeedResult> {
  return commands.testNodeSpeed(groupName, proxyName)
}
