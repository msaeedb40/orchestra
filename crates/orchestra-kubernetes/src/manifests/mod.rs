//! Standard CNI and cluster addon manifest templates.

use orchestra_core::cluster::ClusterSpec;
use orchestra_core::network::CniPlugin;

/// Generates standard CNI plugin manifest based on cluster specification.
pub fn generate_cni_manifest(spec: &ClusterSpec) -> Option<String> {
    match spec.cni_plugin {
        CniPlugin::OrchestraNet => Some(orchestranet_manifest(&spec.pod_cidr)),
        CniPlugin::Calico | CniPlugin::Cilium | CniPlugin::None => None,
    }
}

/// Generates Orchestra's native lightweight CNI manifest (ConfigMap + RBAC + DaemonSet).
fn orchestranet_manifest(pod_cidr: &str) -> String {
    format!(
        r#"apiVersion: v1
kind: ConfigMap
metadata:
  name: orchestranet-config
  namespace: kube-system
data:
  pod-cidr: "{pod_cidr}"
  cni-conf.json: |
    {{
      "cniVersion": "1.0.0",
      "name": "orchestranet",
      "plugins": [
        {{
          "type": "bridge",
          "bridge": "orch-cni0",
          "isGateway": true,
          "ipMasq": true,
          "hairpinMode": true,
          "ipam": {{
            "type": "host-local",
            "ranges": [[{{ "subnet": "__NODE_POD_CIDR__" }}]],
            "routes": [{{ "dst": "0.0.0.0/0" }}]
          }}
        }},
        {{
          "type": "portmap",
          "capabilities": {{ "portMappings": true }}
        }},
        {{
          "type": "loopback"
        }}
      ]
    }}
---
apiVersion: v1
kind: ServiceAccount
metadata:
  name: orchestranet
  namespace: kube-system
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata:
  name: orchestranet
rules:
  - apiGroups: [""]
    resources: ["nodes"]
    verbs: ["get", "list", "watch"]
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRoleBinding
metadata:
  name: orchestranet
roleRef:
  apiGroup: rbac.authorization.k8s.io
  kind: ClusterRole
  name: orchestranet
subjects:
  - kind: ServiceAccount
    name: orchestranet
    namespace: kube-system
---
apiVersion: apps/v1
kind: DaemonSet
metadata:
  name: orchestranet
  namespace: kube-system
  labels:
    k8s-app: orchestranet
spec:
  selector:
    matchLabels:
      k8s-app: orchestranet
  template:
    metadata:
      labels:
        k8s-app: orchestranet
    spec:
      hostNetwork: true
      serviceAccountName: orchestranet
      tolerations:
        - operator: Exists
          effect: NoSchedule
      initContainers:
        - name: install-cni
          image: busybox:1.36
          command:
            - /bin/sh
            - -c
            - |
              set -e
              mkdir -p /etc/cni/net.d
              POD_CIDR=$(cat /etc/orchestranet/pod-cidr)
              sed "s|__NODE_POD_CIDR__|$POD_CIDR|g" /etc/orchestranet/cni-conf.json > /etc/cni/net.d/10-orchestranet.conflist
              sysctl -w net.ipv4.ip_forward=1 || true
          securityContext:
            privileged: true
          volumeMounts:
            - name: cni-net-d
              mountPath: /etc/cni/net.d
            - name: config
              mountPath: /etc/orchestranet
      containers:
        - name: orchestranet-agent
          image: busybox:1.36
          command: ["/bin/sh", "-c", "while true; do sleep 3600; done"]
          securityContext:
            privileged: true
      volumes:
        - name: cni-net-d
          hostPath:
            path: /etc/cni/net.d
        - name: config
          configMap:
            name: orchestranet-config
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cni_manifest_generation() {
        let mut spec = ClusterSpec::new("dev", "v1.36.6");
        spec.cni_plugin = CniPlugin::OrchestraNet;
        spec.pod_cidr = "10.10.0.0/16".to_string();
        let manifest = generate_cni_manifest(&spec).unwrap();
        assert!(manifest.contains("orchestranet-config"));
        assert!(manifest.contains("kind: DaemonSet"));
        assert!(manifest.contains("10-orchestranet.conflist"));
        assert!(manifest.contains("10.10.0.0/16"));
    }
}
