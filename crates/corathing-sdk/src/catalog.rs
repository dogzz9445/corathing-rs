//! 등록된 위젯과 데이터소스를 보드 파일을 살피는 쪽([`board_file`](corathing_core::board_file))에 보여 준다.
//! 플러그인이 여기서 고장 나면 그 자리가 틀린 것으로 나온다.

use corathing_core::board_file::{Catalog, Kind};
use corathing_core::datasource::{self, Vetted};
use corathing_core::live::ActionInfo;
use corathing_runtime::guard::catch;
use serde_json::Value as Json;

use crate::Registry;

const BROKE: &str = "플러그인이 이것을 살피다 멈췄어요";

impl Catalog for Registry {
    fn widgets(&self) -> Vec<String> {
        Registry::widgets(self).iter().map(|w| w.key().to_string()).collect()
    }

    fn sources(&self) -> Vec<String> {
        self.data_sources().iter().map(|s| s.key().to_string()).collect()
    }

    fn widget(&self, key: &str) -> Option<Kind> {
        let widget = self.find(key)?;
        catch(|| Kind {
            name: widget.display_name().into(),
            description: String::new(),
            version: widget.config_version(),
            fields: widget.options(),
            default: widget.default_state(),
            example: widget.example(),
            size: widget.default_size(),
        })
        .ok()
    }

    fn source(&self, key: &str) -> Option<Kind> {
        let source = self.find_source(key)?;
        catch(|| Kind {
            name: source.display_name().into(),
            description: source.description().into(),
            version: source.config_version(),
            fields: source.config_fields(),
            default: source.default_config(),
            example: source.example(),
            size: (0, 0),
        })
        .ok()
    }

    fn upgrade_state(&self, widget: &str, from: u32, state: Json) -> Result<Json, String> {
        let widget = self.find(widget).ok_or(BROKE)?;
        datasource::upgrade(from, widget.config_version(), state, |from, state| catch(|| widget.migrate(from, state)).map_err(|_| BROKE)?)
    }

    fn upgrade_config(&self, source: &str, from: u32, config: Json) -> Result<Json, String> {
        let source = self.find_source(source).ok_or(BROKE)?;
        datasource::upgrade(from, source.config_version(), config, |from, config| catch(|| source.migrate(from, config)).map_err(|_| BROKE)?)
    }

    fn vet(&self, source: &str, config: Json) -> Result<Vetted, Vec<String>> {
        let broke = || vec![format!("전체: {BROKE}")];
        let source = self.find_source(source).ok_or_else(broke)?;
        catch(|| source.vet(config)).map_err(|_| broke())?
    }

    fn actions(&self, source: &str) -> Vec<ActionInfo> {
        // 만들기만 하고 띄우지 않는다. 설정도 파일의 것이 아니라 플러그인의 예다.
        self.find_source(source).and_then(|s| catch(|| s.source(&s.example()).actions()).ok()).unwrap_or_default()
    }

    fn runs(&self, widget: &str, state: &Json) -> Vec<String> {
        self.find(widget).and_then(|w| catch(|| w.runs(state)).ok()).unwrap_or_else(|| vec![BROKE.into()])
    }
}
