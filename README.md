# Orchestra Helm Repository

Hosted on GitHub Pages (`orchestra-pg` branch).

```bash
helm repo add orchestra https://msaeedb40.github.io/orchestra/
helm repo update

helm upgrade --install orchestra orchestra/orchestra \
  -n orchestra-system --create-namespace \
  --set mesh.agent.clusterName=<cluster-name> \
  --set mesh.agent.cni=<cilium|calico>
```
