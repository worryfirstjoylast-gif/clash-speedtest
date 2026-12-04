import { useLockFn } from 'ahooks'
import { useState } from 'react'

import { showNotice } from '@/services/notice-service'
import { testNodeSpeed, type NodeSpeedResult } from '@/services/speed'
import { type ResolvedProxyMember } from '@/types/proxy-view'

const INITIAL_SPEED: NodeSpeedResult = {
  nodeName: '',
  groupName: null,
  downloadBps: 0,
  uploadBps: 0,
  downloadDisplay: '',
  uploadDisplay: '',
}

export function useProxySpeedState(
  member: ResolvedProxyMember,
  groupName: string,
) {
  const [speed, setSpeed] = useState<NodeSpeedResult>(INITIAL_SPEED)
  const [testing, setTesting] = useState(false)

  const onSpeedTest = useLockFn(async () => {
    if (member.kind !== 'node' || testing) return
    setTesting(true)
    setSpeed(INITIAL_SPEED)
    try {
      setSpeed(await testNodeSpeed(groupName, member.ref.name))
    } catch (error) {
      showNotice.error(error instanceof Error ? error.message : String(error))
    } finally {
      setTesting(false)
    }
  })

  return { speed, testing, onSpeedTest }
}
