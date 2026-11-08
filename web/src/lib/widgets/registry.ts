import type { Component } from 'svelte';
import type { WidgetNodeProps } from '../components/widgets/types';
import WidgetButton from '../components/widgets/WidgetButton.svelte';
import WidgetCallout from '../components/widgets/WidgetCallout.svelte';
import WidgetCard from '../components/widgets/WidgetCard.svelte';
import WidgetChart from '../components/widgets/WidgetChart.svelte';
import WidgetCheckBox from '../components/widgets/WidgetCheckBox.svelte';
import WidgetChoicePicker from '../components/widgets/WidgetChoicePicker.svelte';
import WidgetColumn from '../components/widgets/WidgetColumn.svelte';
import WidgetDivider from '../components/widgets/WidgetDivider.svelte';
import WidgetList from '../components/widgets/WidgetList.svelte';
import WidgetMetric from '../components/widgets/WidgetMetric.svelte';
import WidgetProgress from '../components/widgets/WidgetProgress.svelte';
import WidgetRow from '../components/widgets/WidgetRow.svelte';
import WidgetSlider from '../components/widgets/WidgetSlider.svelte';
import WidgetTable from '../components/widgets/WidgetTable.svelte';
import WidgetTabs from '../components/widgets/WidgetTabs.svelte';
import WidgetText from '../components/widgets/WidgetText.svelte';
import WidgetTextField from '../components/widgets/WidgetTextField.svelte';

/** Static catalog map. Never keyed by dynamic import or model-provided paths. */
export const widgetRegistry: Record<string, Component<WidgetNodeProps>> = {
  Chart: WidgetChart,
  Table: WidgetTable,
  Card: WidgetCard,
  Text: WidgetText,
  Row: WidgetRow,
  Column: WidgetColumn,
  List: WidgetList,
  Metric: WidgetMetric,
  Callout: WidgetCallout,
  Divider: WidgetDivider,
  Tabs: WidgetTabs,
  Progress: WidgetProgress,
  Button: WidgetButton,
  TextField: WidgetTextField,
  CheckBox: WidgetCheckBox,
  ChoicePicker: WidgetChoicePicker,
  Slider: WidgetSlider
};
